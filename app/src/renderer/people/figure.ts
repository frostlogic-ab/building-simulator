import {
  BufferAttribute,
  type BufferGeometry,
  CapsuleGeometry,
  Euler,
  Matrix4,
  Quaternion,
  Vector3,
} from 'three/webgpu'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { box, cylinder, type Point, roundedBox, sphere } from '../scene/geometry'
import { type Part, PARTS } from './outfits'

/** How someone can stay in one place. */
export const POSES = ['desk', 'eating', 'sofa', 'standing', 'working'] as const
export type Pose = (typeof POSES)[number]

/** Whether someone sits in this pose, on the chair or the sofa in the same place. */
export const isSeated = (pose: Pose): boolean => pose !== 'standing' && pose !== 'working'

/** From far away nobody sees that a person has fewer corners. */
export type Detail = 'near' | 'far'

const HIPS: Readonly<Record<Pose, number>> = {
  desk: 0.52,
  eating: 0.52,
  sofa: 0.44,
  standing: 0.88,
  working: 0.88,
}

const ONE = new Vector3(1, 1, 1)

/** Collects the limbs of one figure. Each corner knows which part of the person it is on. */
class Limbs {
  private readonly shapes: BufferGeometry[] = []

  constructor(private readonly detail: Detail) {}

  add(part: Part, shape: BufferGeometry, at: Point, rotation: Point = [0, 0, 0]): this {
    const tilt = new Quaternion().setFromEuler(new Euler(...rotation))
    shape.applyMatrix4(new Matrix4().compose(new Vector3(...at), tilt, ONE))
    shape.deleteAttribute('uv')
    const { count } = shape.getAttribute('position')
    const parts = new Float32Array(count).fill(PARTS.indexOf(part))
    this.shapes.push(shape.setAttribute('part', new BufferAttribute(parts, 1)))
    return this
  }

  limb(radius: number, length: number): BufferGeometry {
    return this.detail === 'near'
      ? new CapsuleGeometry(radius, length, 5, 12)
      : new CapsuleGeometry(radius, length, 2, 6)
  }

  ball(radius: number, segments: number): BufferGeometry {
    return sphere(radius, this.detail === 'near' ? segments : 6)
  }

  shoe(width: number, height: number, length: number): BufferGeometry {
    return this.detail === 'near'
      ? roundedBox(width, height, length, 0.03)
      : box(width, height, length)
  }

  /** The body, the neck and the head. */
  upperBody(hips: number, lean: number): this {
    const near = this.detail === 'near'
    this.add('top', this.limb(0.145, 0.32).scale(1.22, 1, 0.82), [0, hips + 0.3, 0], [lean, 0, 0])
    this.add('skin', this.ball(0.105, 16).scale(0.9, 1.12, 1), [0, hips + 0.76, 0.02])
    const hair = this.ball(0.112, 16).scale(0.93, 0.95, 1)
    this.add('hair', hair, [0, hips + 0.795, -0.012], [-0.25, 0, 0])
    if (near) this.add('skin', cylinder(0.045, 0.12, 10), [0, hips + 0.62, 0])
    return this
  }

  build(): BufferGeometry {
    // Only shapes that all have an index can be merged.
    const shapes = this.shapes.map((it) => {
      if (it.index) return it
      return it.setIndex([...Array(it.getAttribute('position').count).keys()])
    })
    return mergeGeometries(shapes)
  }
}

/** Someone in this pose, from the 3D design. They look along z, and their feet are at zero. */
export function figure(pose: Pose, detail: Detail): BufferGeometry {
  const hips = HIPS[pose]
  const it = new Limbs(detail).upperBody(hips, isSeated(pose) ? 0.06 : 0)
  for (const side of [-1, 1]) {
    if (isSeated(pose)) addSeatedLeg(it, hips, side)
    else {
      it.add('legs', it.limb(0.078, 0.66), [side * 0.09, 0.46, 0])
      it.add('shoes', it.shoe(0.1, 0.08, 0.26), [side * 0.09, 0.04, 0.04])
    }
    if (pose === 'standing') addArmAtSide(it, hips, side)
    else if (pose === 'eating' && side === 1) addArmAtMouth(it, hips)
    else addArmInFront(it, hips, side)
  }
  return it.build()
}

function addSeatedLeg(it: Limbs, hips: number, side: number): void {
  it.add('legs', it.limb(0.075, 0.34), [side * 0.1, hips + 0.02, 0.22], [Math.PI / 2, 0, 0])
  it.add('legs', it.limb(0.055, 0.34), [side * 0.1, hips - 0.24, 0.43], [0.08, 0, 0])
  it.add('shoes', it.shoe(0.09, 0.07, 0.24), [side * 0.1, 0.04, 0.5])
}

/** The hands are on a keyboard, a table or a worktop. */
function addArmInFront(it: Limbs, hips: number, side: number): void {
  it.add('top', it.limb(0.045, 0.22), [side * 0.21, hips + 0.36, 0.05], [-0.45, 0, 0])
  it.add('top', it.limb(0.038, 0.2), [side * 0.18, hips + 0.25, 0.24], [1.35, 0, -side * 0.25])
  it.add('skin', it.ball(0.042, 8), [side * 0.14, hips + 0.27, 0.39])
}

function addArmAtMouth(it: Limbs, hips: number): void {
  it.add('top', it.limb(0.045, 0.22), [0.21, hips + 0.38, 0.09], [-0.8, 0, 0])
  it.add('top', it.limb(0.038, 0.2), [0.16, hips + 0.45, 0.24], [0.5, 0, 0.45])
  it.add('skin', it.ball(0.042, 8), [0.1, hips + 0.6, 0.24])
}

function addArmAtSide(it: Limbs, hips: number, side: number): void {
  it.add('top', it.limb(0.046, 0.26), [side * 0.225, hips + 0.34, 0], [0.05, 0, side * 0.12])
  it.add('top', it.limb(0.038, 0.24), [side * 0.24, hips + 0.09, 0.07], [-0.5, 0, 0])
  it.add('skin', it.ball(0.042, 8), [side * 0.24, hips - 0.05, 0.15])
}

/** Where the legs and the arms of someone who walks turn, at the left side. */
export const HIP: Point = [0.09, 0.86, 0]
export const SHOULDER: Point = [0.225, 1.36, 0]

/** Someone who walks, without the legs and the arms. */
export const walkingBody = (): BufferGeometry =>
  new Limbs('near').upperBody(HIPS.standing, 0.04).build()

/** A leg that hangs down from zero. */
export function walkingLeg(): BufferGeometry {
  const it = new Limbs('near')
  it.add('legs', it.limb(0.078, 0.66), [0, 0.46 - HIP[1], 0])
  it.add('shoes', it.shoe(0.1, 0.08, 0.26), [0, 0.04 - HIP[1], 0.04])
  return it.build()
}

/** An arm that hangs down from zero, with the elbow a little bent. */
export function walkingArm(): BufferGeometry {
  const it = new Limbs('near')
  it.add('top', it.limb(0.046, 0.24), [0, -0.15, 0])
  it.add('top', it.limb(0.038, 0.22), [0, -0.39, 0.05], [-0.4, 0, 0])
  it.add('skin', it.ball(0.042, 8), [0, -0.53, 0.12])
  return it.build()
}

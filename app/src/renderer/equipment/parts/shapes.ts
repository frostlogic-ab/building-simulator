import {
  type BufferGeometry,
  ExtrudeGeometry,
  LatheGeometry,
  Matrix4,
  Path,
  Shape,
  ShapeUtils,
  TorusGeometry,
  Vector2,
  Vector3,
} from 'three/webgpu'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { markDetail } from '../../scene/details'
import type { Point } from '../../scene/geometry'

export const QUARTER = Math.PI / 2

/** Turns a cylinder or a torus so that its axis is x. */
export const ALONG_X: Point = [0, 0, QUARTER]
export const RING_ALONG_X: Point = [0, QUARTER, 0]
/** Turns a cylinder so that its axis is z. */
export const ALONG_Z: Point = [QUARTER, 0, 0]

/** Numbers from 0 up to `count`. */
export const count = (count: number) => Array.from({ length: count }, (_, i) => i)

/** A point of a circle around x. The angle starts at the top and goes to the front. */
export const around = (x: number, radius: number, angle: number): Point => [
  x,
  Math.cos(angle) * radius,
  Math.sin(angle) * radius,
]

/**
 * A round shape that a lathe makes, around x. The profile is a closed line, either way round. With
 * `isOpen` there is no surface between its last point and its first one, because nobody can see it.
 */
export function turned(
  profile: readonly (readonly [radius: number, x: number])[],
  segments = 48,
  isOpen = false,
): BufferGeometry {
  const points = profile.map(([radius, x]) => new Vector2(radius, x))
  // The surface only looks outwards when the line goes against the clock.
  if (ShapeUtils.isClockWise(points)) points.reverse()
  // Each edge is a shape of its own, or the light would go round the corners.
  const edges = points.slice(0, isOpen ? -1 : undefined).map((point, i) => {
    const next = points[(i + 1) % points.length] ?? point
    return new LatheGeometry([point, next], segments)
  })
  return mergeGeometries(edges).rotateZ(-QUARTER)
}

/** A tube around x with walls from `inner` to `outer`. */
export const ring = (inner: number, outer: number, length: number, segments = 48) =>
  turned(
    [
      [inner, -length / 2],
      [outer, -length / 2],
      [outer, length / 2],
      [inner, length / 2],
    ],
    segments,
  )

/**
 * A ring that sits tight around something with this radius, along x. It has no inner surface. It has as
 * many sides as it needs so that what is in it, which has `sides` itself, does not stick out. From far
 * away it is too narrow to be seen.
 */
export function clip(
  radius: number,
  thickness: number,
  length: number,
  sides: number,
): BufferGeometry {
  const [inner, outer] = [radius * 0.98, radius + thickness]
  const needed = Math.ceil(Math.PI / Math.acos(radius / outer) / 4) * 4
  const shape = turned(
    [
      [inner, -length / 2],
      [outer, -length / 2],
      [outer, length / 2],
      [inner, length / 2],
    ],
    Math.max(sides, Math.min(needed, 48)),
    true,
  )
  return markDetail(shape, length)
}

/** A plate across x with a round hole. `up` is where the hole is, from the middle. */
export function plateWithHole(
  width: number,
  height: number,
  thickness: number,
  radius: number,
  up = 0,
): BufferGeometry {
  const [w, h] = [width / 2, height / 2]
  const shape = new Shape([
    new Vector2(-w, -h),
    new Vector2(w, -h),
    new Vector2(w, h),
    new Vector2(-w, h),
  ])
  shape.holes.push(new Path().absarc(0, up, radius, 0, Math.PI * 2, true))
  return new ExtrudeGeometry(shape, { depth: thickness, bevelEnabled: false, curveSegments: 40 })
    .translate(0, 0, -thickness / 2)
    .rotateY(QUARTER)
}

/** A flat outline, given as points towards x and y, with a thickness along z. */
export function slab(outline: readonly (readonly [number, number])[], thickness: number) {
  const shape = new Shape(outline.map(([x, y]) => new Vector2(x, y)))
  return new ExtrudeGeometry(shape, { depth: thickness, bevelEnabled: false }).translate(
    0,
    0,
    -thickness / 2,
  )
}

const TO_THE_FRONT = new Matrix4().makeBasis(
  new Vector3(0, 1, 0),
  new Vector3(0, 0, 1),
  new Vector3(1, 0, 0),
)

/** Half a ring that joins two tubes above each other and sticks out to the front. */
export const bend = (radius: number, thickness: number) =>
  new TorusGeometry(radius, thickness, 8, 12, Math.PI).applyMatrix4(TO_THE_FRONT)

import { BackSide, Color, Mesh, MeshBasicNodeMaterial, SphereGeometry, Vector3 } from 'three/webgpu'
import {
  dot,
  exp,
  float,
  floor,
  Fn,
  fract,
  max,
  mix,
  normalize,
  positionLocal,
  sin,
  smoothstep,
  step,
  uniform,
  vec2,
  vec3,
} from 'three/tsl'
import type { Node } from 'three/webgpu'
import type { Sun } from './sun'

/** The colours of the sky while the sun is at `altitude` degrees. */
interface SkyColours {
  altitude: number
  top: Color
  middle: Color
  horizon: Color
  sun: Color
  /** How bright the sun shines. */
  strength: number
}

const key = (
  altitude: number,
  top: string,
  middle: string,
  horizon: string,
  sun: string,
  strength: number,
): SkyColours => ({
  altitude,
  top: new Color(top),
  middle: new Color(middle),
  horizon: new Color(horizon),
  sun: new Color(sun),
  strength,
})

/** From the 3D design. */
const KEYS = [
  key(-14, '#04070f', '#0a1526', '#1b2a40', '#ffb070', 0),
  key(-7, '#0b1a3c', '#25417a', '#6d739c', '#ff8a5a', 0.15),
  key(-2, '#1d3f78', '#5f78ac', '#e2957a', '#ff8a48', 0.7),
  key(1.5, '#2f62a8', '#7e9ccb', '#f3b083', '#ff9c55', 1.6),
  key(6, '#3f7cc4', '#93b6dc', '#f3cda4', '#ffc184', 2.8),
  key(14, '#4a8fd6', '#a9cdea', '#e4ecef', '#ffe9cf', 3.4),
  key(90, '#3f86d2', '#9fc8ea', '#dfeaf0', '#fff4e2', 3.8),
] as const

const clamp01 = (value: number) => Math.min(1, Math.max(0, value))

/** The colours at any altitude, mixed from the two nearest keys. */
export function skyColours(altitude: number): SkyColours {
  const next = KEYS.findIndex((candidate) => candidate.altitude >= altitude)
  const above = KEYS[next === -1 ? KEYS.length - 1 : next] ?? KEYS[0]
  const below = KEYS[(next === -1 ? KEYS.length : next) - 1] ?? KEYS[0]
  const span = above.altitude - below.altitude
  const share = span === 0 ? 0 : clamp01((altitude - below.altitude) / span)
  const blend = (part: 'top' | 'middle' | 'horizon' | 'sun') =>
    below[part].clone().lerp(above[part], share)
  return {
    altitude,
    top: blend('top'),
    middle: blend('middle'),
    horizon: blend('horizon'),
    sun: blend('sun'),
    strength: below.strength + (above.strength - below.strength) * share,
  }
}

/** Closer than what the camera sees, so that the sky is always there. */
const RADIUS = 700

/** The sky with its sun glow, thin clouds and stars. */
export class Sky {
  readonly horizon = uniform(new Color())
  /** What the horizon fades to below the ground. */
  readonly ground = uniform(new Color())
  private readonly top = uniform(new Color())
  private readonly middle = uniform(new Color())
  private readonly sun = uniform(new Color())
  private readonly towardsSun = uniform(new Vector3(0, 1, 0))
  private readonly stars = uniform(0)
  /** What the camera sees of its brightness. The light that it gives stays the same. */
  readonly brightness = uniform(1)

  /** The sky as the camera sees it. */
  readonly mesh = this.createMesh(false)
  /** The sky as a source of light: with the sun itself, and with the ground below it. */
  readonly light = this.createMesh(true)

  set({ altitude, direction }: Sun): void {
    const colours = skyColours(altitude)
    this.top.value.copy(colours.top)
    this.middle.value.copy(colours.middle)
    this.horizon.value.copy(colours.horizon)
    this.sun.value.copy(colours.sun).multiplyScalar(clamp01((altitude + 14) / 14))
    this.towardsSun.value.set(...direction)
    this.stars.value = clamp01((-altitude - 5) / 6)

    const ground = this.ground.value.copy(colours.top).lerp(colours.middle, 0.3)
    const grey = ground.r * 0.3 + ground.g * 0.5 + ground.b * 0.2
    ground.lerp(new Color(grey * 0.92, grey, grey * 1.16), 0.5).multiplyScalar(0.42)
  }

  private createMesh(asLight: boolean): Mesh {
    const material = new MeshBasicNodeMaterial({ side: BackSide, depthWrite: false, fog: false })
    material.colorNode = this.colour(asLight)
    const mesh = new Mesh(new SphereGeometry(RADIUS, 48, 32), material)
    mesh.frustumCulled = false
    mesh.renderOrder = -10
    return mesh
  }

  private colour(asLight: boolean) {
    return Fn(() => {
      const direction = normalize(positionLocal)
      const height = direction.y
      const up = max(height, 0)
      const nearSun = max(dot(direction, this.towardsSun), 0)
      const flat = (towards: Node<'vec3'>) => normalize(vec3(towards.x, 0.0001, towards.z))
      const sameSide = max(dot(flat(direction), flat(this.towardsSun)), 0)
        .pow(3)
        .mul(0.35)

      const sky = mix(this.horizon, this.middle, smoothstep(0, 0.22, height)).toVar()
      sky.assign(mix(sky, this.top, smoothstep(0.12, 0.75, height)))
      const glow = nearSun.pow(6).mul(0.22).add(nearSun.pow(90).mul(0.7))
      sky.addAssign(this.sun.mul(glow.add(sameSide.mul(exp(up.mul(-7))))))

      const at = direction.xz.div(up.add(0.22))
      const thickness = noise(at.mul(1.6))
        .mul(0.55)
        .add(noise(at.mul(3.9).add(7)).mul(0.3))
        .add(noise(at.mul(9).add(3)).mul(0.15))
      const cloud = smoothstep(0.5, 0.92, thickness)
        .mul(smoothstep(0.02, 0.2, height))
        .mul(float(1).sub(this.stars.mul(0.6)))
      const lit = this.horizon.mul(1.05).add(this.sun.mul(nearSun.pow(3).mul(0.4)))
      sky.assign(mix(sky, lit, cloud.mul(0.55)))

      const cell = floor(direction.mul(260))
      const star = step(0.9975, random(cell)).mul(smoothstep(0.1, 0.4, height))
      sky.addAssign(vec3(0.7, 0.8, 1).mul(star.mul(this.stars).mul(random(cell.add(1)))))

      const depth = asLight
        ? smoothstep(0, 0.2, height.negate())
        : smoothstep(-0.03, 0.3, height.negate())
      const below = mix(this.horizon, this.ground, depth).add(
        this.sun.mul(sameSide.mul(exp(height.mul(5)))),
      )
      const all = height.lessThan(0).select(below, sky)
      return asLight ? all.add(this.sun.mul(step(0.995, nearSun).mul(6))) : all.mul(this.brightness)
    })()
  }
}

function random(at: Node<'vec3'>): Node<'float'> {
  return fract(sin(dot(at, vec3(12.9898, 78.233, 37.719))).mul(43758.5453))
}

/** Smooth random hills between 0 and 1. */
function noise(at: Node<'vec2'>): Node<'float'> {
  const cell = floor(at)
  const inside = fract(at)
  const eased = inside.mul(inside).mul(vec2(3).sub(inside.mul(2)))
  const corner = (x: number, y: number) => random(vec3(cell.add(vec2(x, y)), 1))
  return mix(
    mix(corner(0, 0), corner(1, 0), eased.x),
    mix(corner(0, 1), corner(1, 1), eased.x),
    eased.y,
  )
}

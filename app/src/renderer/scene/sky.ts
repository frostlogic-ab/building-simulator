import { BackSide, Color, Mesh, MeshBasicNodeMaterial, SphereGeometry, Vector3 } from 'three/webgpu'
import {
  cameraPosition,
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
  positionWorld,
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
/** Until the camera is this far away the sky stays where it is. From there on it comes along. */
const STAYS = 150

/** What the sky is like now. Materials outside use it too, for what fades into the distance. */
const now = {
  top: uniform(new Color()),
  middle: uniform(new Color()),
  horizon: uniform(new Color()),
  /** What the horizon fades to below the ground. */
  ground: uniform(new Color()),
  sun: uniform(new Color()),
  towardsSun: uniform(new Vector3(0, 1, 0)),
  stars: uniform(0),
  /** How much of it clouds cover, from 0 to 1. */
  clouds: uniform(0),
}

/** How light it is outside: 0 at night, 1 by day. */
export const daytime = uniform(1)

/** How strongly the lamps outside shine, from 0 to 1, when it is as light as `daytime` says. */
export function lampsOutsideAt(day: number): number {
  const share = clamp01((day - 0.25) / 0.35)
  return 1 - share * share * (3 - 2 * share)
}

/** The light of the sun on something far away that faces it, and towards where it is. */
export const farSun = { colour: uniform(new Vector3()), towards: now.towardsSun }

/** Under a closed cover of clouds all is grey, and this much darker. */
const OVERCAST = { grey: 0.86, dark: 0.9 }

/** The light of the sun that gets through the clouds, from 0 to 1. */
export const throughClouds = (clouds: number): number => 1 - 0.94 * clouds ** 1.5

/** The sky with its sun glow, clouds and stars. */
export class Sky {
  /** What the camera sees of its brightness. The light that it gives stays the same. */
  readonly brightness = uniform(1)

  /** The sky as the camera sees it. */
  readonly mesh = this.createMesh(false)
  /** The sky as a source of light: with the sun itself, and with the ground below it. */
  readonly light = this.createMesh(true)

  /** `clouds` says how much of the sky they cover, from 0 to 1. */
  set({ altitude, direction }: Sun, clouds: number): void {
    const colours = skyColours(altitude)
    const { grey: share, dark } = OVERCAST
    for (const colour of [colours.top, colours.middle, colours.horizon]) {
      const light = colour.r * 0.3 + colour.g * 0.5 + colour.b * 0.2
      const grey = new Color(light * 0.95, light, light * 1.07)
      colour.lerp(grey.multiplyScalar(dark), share * clouds ** 1.5)
    }
    now.top.value.copy(colours.top)
    now.middle.value.copy(colours.middle)
    now.horizon.value.copy(colours.horizon)
    // Clouds also stand between the user and the glow around the sun.
    const glow = clamp01((altitude + 14) / 14) * throughClouds(clouds)
    now.sun.value.copy(colours.sun).multiplyScalar(glow)
    now.towardsSun.value.set(...direction)
    now.stars.value = clamp01((-altitude - 5) / 6) * (1 - clouds)
    now.clouds.value = clouds
    daytime.value = clamp01((altitude + 8) / 14)
    farSun.colour.value
      .setFromColor(colours.sun)
      .multiplyScalar(clamp01((altitude + 0.6) / 3) * throughClouds(clouds))

    const ground = now.ground.value.copy(colours.top).lerp(colours.middle, 0.3)
    const grey = ground.r * 0.3 + ground.g * 0.5 + ground.b * 0.2
    ground.lerp(new Color(grey * 0.92, grey, grey * 1.16), 0.5).multiplyScalar(0.42)
  }

  /** Keeps the sky around the camera, also when that is far away from a large building. */
  follow(camera: Vector3): void {
    const away = camera.length()
    this.mesh.position.copy(camera).multiplyScalar(Math.max(0, 1 - STAYS / Math.max(away, 1)))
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
      const nearSun = max(dot(direction, now.towardsSun), 0)
      const sky = clearSky(direction).toVar()

      const at = direction.xz.div(up.add(0.22))
      const thickness = noise(at.mul(1.6))
        .mul(0.55)
        .add(noise(at.mul(3.9).add(7)).mul(0.3))
        .add(noise(at.mul(9).add(3)).mul(0.15))
      // A few thin ones on a clear day, and more and thicker ones until there is no gap left.
      const cloud = smoothstep(
        now.clouds.mul(-0.62).add(0.5),
        now.clouds.mul(-0.55).add(0.92),
        thickness,
      )
        .mul(smoothstep(0.02, 0.2, height))
        .mul(float(1).sub(now.stars.mul(0.6)))
      const relief = mix(1.05, thickness.mul(-0.5).add(1.2), now.clouds)
      const lit = now.horizon.mul(relief).add(now.sun.mul(nearSun.pow(3).mul(0.4)))
      sky.assign(mix(sky, lit, cloud.mul(now.clouds.mul(0.35).add(0.55))))

      const cell = floor(direction.mul(260))
      const star = step(0.9975, random(cell)).mul(smoothstep(0.1, 0.4, height))
      sky.addAssign(vec3(0.7, 0.8, 1).mul(star.mul(now.stars).mul(random(cell.add(1)))))

      const all = height.lessThan(0).select(underHorizon(direction, asLight), sky)
      return asLight ? all.add(now.sun.mul(step(0.995, nearSun).mul(6))) : all.mul(this.brightness)
    })()
  }
}

/** How much a direction is on the side of the sun, where the sky is lighter close to the ground. */
function onSunSide(direction: Node<'vec3'>): Node<'float'> {
  const flat = (towards: Node<'vec3'>) => normalize(vec3(towards.x, 0.0001, towards.z))
  return max(dot(flat(direction), flat(vec3(now.towardsSun))), 0)
    .pow(3)
    .mul(0.35)
}

/** The sky above the horizon, without clouds. */
function clearSky(direction: Node<'vec3'>): Node<'vec3'> {
  const height = direction.y
  const nearSun = max(dot(direction, now.towardsSun), 0)
  const low = mix(now.horizon, now.middle, smoothstep(0, 0.22, height))
  const glow = nearSun.pow(6).mul(0.22).add(nearSun.pow(90).mul(0.7))
  const wide = onSunSide(direction).mul(exp(max(height, 0).mul(-7)))
  return mix(low, now.top, smoothstep(0.12, 0.75, height)).add(now.sun.mul(glow.add(wide)))
}

/** What there is where no ground is: the haze far below. */
function underHorizon(direction: Node<'vec3'>, asLight: boolean): Node<'vec3'> {
  const down = direction.y.negate()
  const depth = asLight ? smoothstep(0, 0.2, down) : smoothstep(-0.03, 0.3, down)
  const wide = onSunSide(direction).mul(exp(down.mul(-5)))
  return mix(now.horizon, now.ground, depth).add(now.sun.mul(wide))
}

/**
 * The sky that the camera would see behind a point, without its clouds. What takes on this colour
 * can no longer be seen: it is how things outside end in the haze.
 */
export const skyBehind = Fn(() => {
  const direction = normalize(positionWorld.sub(cameraPosition))
  return mix(clearSky(direction), underHorizon(direction, false), step(direction.y, 0))
})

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

import {
  Box3,
  type Color,
  DirectionalLight,
  PMREMGenerator,
  type CubeRenderTarget,
  type Node,
  Scene,
  Sphere,
  Vector3,
  Vector4,
  type WebGPURenderer,
} from 'three/webgpu'
import {
  clamp,
  cos,
  float,
  max,
  min,
  mix,
  normalWorld,
  pmremTexture,
  positionWorld,
  smoothstep,
  step,
  uniform,
  vec3,
  vec4,
} from 'three/tsl'
import { type Fades, SHADOW_ONLY } from './fade'
import type { Point } from './geometry'
import { Sky, skyColours } from './sky'
import type { Sun } from './sun'

const clamp01 = (value: number) => Math.min(1, Math.max(0, value))

/** The light is taken again when the sun has moved this many degrees. */
const SUN_STEP = 0.25
/** The fewest milliseconds between two times, for when a day goes by in a minute. */
const PAUSE = 300

/** The inside of a room, and how it gets its light. */
export interface Room {
  inside: Box3
  /** How the window area is shared between the south, east, north and west side. */
  windows: readonly [south: number, east: number, north: number, west: number]
}

/** What the daylight must know of a building. */
export interface Lit {
  /** The part that matters: shadows are sharp in it, and the first view shows all of it. */
  bounds: Box3
  /** The room. What is in it gets the light of the room, not that of the sky. */
  room?: Room
  /** A space with lamps that are always on. It also gets the light of the sky. */
  workspace?: Box3
  /** Towards the viewer, level with the ground. The moon shines from there. */
  front?: Point
}

/** The moon is high on the open side of the building, so that a winter night is not black. */
const MOON = { left: 34, up: 40, front: 48, color: [0.5, 0.68, 1] } as const

/** Nothing is inside a box that ends before it begins. */
const NOWHERE = new Box3(new Vector3(1, 1, 1), new Vector3(-1, -1, -1))

/** The light of the lamps on a surface close below them. From the 3D design. */
const LAMP_LIGHT = [1.22, 0.96, 0.67] as const
/** The lamps begin this far from the walls. */
const LAMPS_FROM_WALL = 1.2
/** At this many metres from a window, half of its light is left. */
const DAYLIGHT_REACH = 3

/** Lower than this, the sun would throw shadows without end. */
const LOWEST_SUN = 0.17

/**
 * Light from the sun, the moon and the sky, and the light that they and the lamps leave in a room.
 * Both the sky and the lit room are photographed in all directions. The photo of the sky lights
 * what is outside, and the photo of the room what is inside, with one more bounce each time.
 */
export class Daylight {
  readonly sky = new Sky()
  /** How bright the picture must be to look right at this time of the day. */
  exposure = 1

  private readonly light = new DirectionalLight()
  private readonly skyScene = new Scene()
  private readonly generator: PMREMGenerator
  private readonly skyPhoto: CubeRenderTarget
  private roomPhoto: CubeRenderTarget | null = null
  private readonly skyNode
  private readonly roomNode
  private readonly skyBrightness = uniform(1)
  private readonly roomFrom = uniform(NOWHERE.min.clone())
  private readonly roomTo = uniform(NOWHERE.max.clone())
  private readonly workspaceFrom = uniform(NOWHERE.min.clone())
  private readonly workspaceTo = uniform(NOWHERE.max.clone())
  private readonly windows = uniform(new Vector4())
  /** 0 when the lamps are off, 1 when they are on. */
  private readonly lamps = uniform(0)
  /** How much of the light in the room comes through the windows, from 0 to 1. */
  private readonly daylightShare = uniform(0)
  private readonly moon = new Vector3(0, 1, 0)
  private readonly bounds = new Sphere(new Vector3(), 10)
  private readonly towardsLight = new Vector3(0, 1, 0)
  private readonly photographedSun = new Vector3()
  private photographedAt = -Infinity
  private outdated = true

  constructor(
    private readonly renderer: WebGPURenderer,
    private readonly scene: Scene,
    private readonly fades: Fades,
  ) {
    this.generator = new PMREMGenerator(renderer)
    this.skyScene.add(this.sky.light)
    this.skyPhoto = this.generator.fromScene(this.skyScene, 0, 1, 1000, { size: 128 })
    this.skyNode = pmremTexture(this.skyPhoto.texture)
    this.roomNode = pmremTexture(this.skyPhoto.texture)

    // A little in front of the surface, so that walls get the light of the side they face.
    const at = positionWorld.add(normalWorld.mul(0.05))
    const within = (from: Node<'vec3'>, to: Node<'vec3'>) => {
      const inside = step(from, at).mul(step(at, to))
      return inside.x.mul(inside.y).mul(inside.z)
    }
    const { roomFrom, roomTo, workspaceFrom, workspaceTo } = this
    const workLight = lampLight(workspaceFrom, workspaceTo).mul(0.6)
    scene.environmentNode = mix(
      vec3(this.skyNode)
        .mul(this.skyBrightness)
        .add(workLight.mul(within(workspaceFrom, workspaceTo))),
      vec3(this.roomNode).mul(this.daylightAt()).add(lampLight(roomFrom, roomTo).mul(this.lamps)),
      within(roomFrom, roomTo),
    )

    this.light.castShadow = true
    const { shadow } = this.light
    shadow.mapSize.set(4096, 4096)
    shadow.radius = 2.2
    shadow.bias = -0.0005
    shadow.autoUpdate = false
    shadow.camera.layers.enable(SHADOW_ONLY)
    scene.add(this.sky.mesh, this.light, this.light.target)
  }

  /** Gets ready to light a building. */
  fit({ bounds, room, workspace, front = [0, 0, 1] }: Lit): void {
    bounds.getBoundingSphere(this.bounds)
    const inside = room?.inside ?? NOWHERE
    this.windows.value.set(...(room?.windows ?? [0, 0, 0, 0]))
    const left = new Vector3(-front[2], 0, front[0])
    this.moon
      .set(0, MOON.up, 0)
      .addScaledVector(left, MOON.left)
      .addScaledVector(new Vector3(...front), MOON.front)
      .normalize()
    this.workspaceFrom.value.copy((workspace ?? NOWHERE).min)
    this.workspaceTo.value.copy((workspace ?? NOWHERE).max)
    this.roomFrom.value.copy(inside.min)
    this.roomTo.value.copy(inside.max)
    this.refresh()
  }

  /** Sets how strongly the lamps of the room shine, from 0 to 1. */
  setLamps(level: number): void {
    this.lamps.value = level
  }

  /** Call this when something that throws a shadow or gives light has changed. */
  refresh(): void {
    this.outdated = true
  }

  /** Follows the sun. The costly part waits until the sun has moved enough. */
  update(sun: Sun, now: number): void {
    const { altitude, direction } = sun
    this.sky.set(sun)
    const day = clamp01((altitude + 8) / 14)
    const moon = clamp01((-altitude - 5) / 5)
    // By day the lamps give about half of the light.
    this.daylightShare.value = day * (1 - 0.5 * this.lamps.value)
    this.exposure = 1.3 + (1.06 - 1.3) * day
    this.skyBrightness.value = 0.55 + 0.35 * day + 0.65 * moon
    if (moon > 0) {
      this.light.color.setRGB(...MOON.color)
      this.light.intensity = moon * 0.85
      this.towardsLight.copy(this.moon)
    } else {
      const { sun: colour, strength } = skyColours(altitude)
      this.light.color.copy(colour satisfies Color)
      this.light.intensity = clamp01((altitude + 0.6) / 3) * (2.6 + strength)
      this.towardsLight.set(direction[0], Math.max(direction[1], LOWEST_SUN), direction[2])
      this.towardsLight.normalize()
    }

    const sunNow = new Vector3(...direction)
    const moved = (sunNow.angleTo(this.photographedSun) * 180) / Math.PI
    if (!this.outdated && (moved < SUN_STEP || now - this.photographedAt < PAUSE)) return
    this.photographedSun.copy(sunNow)
    this.photographedAt = now
    this.placeShadow()
    this.photograph(this.outdated ? 2 : 1)
    this.outdated = false
  }

  /**
   * How much brighter than its mean the light from the windows is here. The photo of the room is
   * taken in its middle, but close to a window there is more light, and far away from all less.
   */
  private daylightAt() {
    const at = positionWorld
    const [from, to] = [this.roomFrom, this.roomTo]
    const away = max(vec4(to.z.sub(at.z), to.x.sub(at.x), at.z.sub(from.z), at.x.sub(from.x)), 0)
    const left = vec4(1).div(away.div(DAYLIGHT_REACH).pow(2).add(1))
    const fromWindows = left.dot(this.windows).mul(1.7).add(0.15)
    const hasWindows = step(0.001, this.windows.dot(vec4(1)))
    return mix(float(1), fromWindows, this.daylightShare.mul(hasWindows))
  }

  private placeShadow(): void {
    const { center, radius } = this.bounds
    const { shadow, target } = this.light
    const reach = radius * 3
    this.light.position.copy(center).addScaledVector(this.towardsLight, reach)
    target.position.copy(center)
    const { camera } = shadow
    camera.left = camera.bottom = -radius
    camera.right = camera.top = radius
    camera.near = 0.1
    camera.far = reach * 2
    camera.updateProjectionMatrix()
    // As wide as one or two pixels of the shadow, whatever the size of the building.
    shadow.normalBias = (radius / 4096) * 4
    shadow.needsUpdate = true
  }

  private photograph(bounces: number): void {
    const { generator, renderer, scene, skyScene } = this
    generator.fromScene(skyScene, 0, 1, 1000, { size: 128, renderTarget: this.skyPhoto })
    const [from, to] = [this.roomFrom.value, this.roomTo.value]
    if (from.x > to.x) return
    const position = from.clone().add(to).multiplyScalar(0.5)
    this.fades.whileSolid(() => {
      for (let bounce = 0; bounce < bounces; bounce++) {
        this.roomPhoto = generator.fromScene(scene, 0, 0.1, 1000, {
          size: 128,
          position,
          renderTarget: this.roomPhoto,
        })
        this.roomNode.value = this.roomPhoto.texture
      }
    })
    renderer.setRenderTarget(null)
  }
}

/**
 * The light of long lamps under the whole ceiling, as in the 3D design. It counts as indirect
 * light, so it is darker where things are close together.
 */
function lampLight(from: Node<'vec3'>, to: Node<'vec3'>): Node<'vec3'> {
  const at = positionWorld
  // The closest place under the ceiling that has a lamp.
  const middle = from.add(to).mul(0.5)
  const [low, high] = [min(from.add(LAMPS_FROM_WALL), middle), max(to.sub(LAMPS_FROM_WALL), middle)]
  const lamp = clamp(at, low, high)
  const towards = vec3(lamp.x.sub(at.x), max(to.y.sub(at.y), 0.25), lamp.z.sub(at.z))
  const squared = towards.dot(towards)
  const facing = clamp(normalWorld.dot(towards.div(squared.sqrt())).mul(0.62).add(0.38), 0, 1)
  // A little brighter right under each row.
  const rows = cos(at.z.sub(from.z).mul((2 * Math.PI) / 3))
    .mul(-0.14)
    .add(0.86)
  const toWall = min(min(at.x.sub(from.x), to.x.sub(at.x)), min(at.z.sub(from.z), to.z.sub(at.z)))
  const corner = smoothstep(0, 0.9, toWall).mul(0.35).add(0.65)
  const strength = facing.mul(rows).mul(corner).mul(1.35).div(squared.mul(0.055).add(1))
  return vec3(...LAMP_LIGHT).mul(strength)
}

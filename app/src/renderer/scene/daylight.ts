import {
  Box3,
  type Color,
  CubeCamera,
  CubeRenderTarget,
  DataTexture,
  DirectionalLight,
  FloatType,
  HalfFloatType,
  type Node,
  PerspectiveCamera,
  PMREMGenerator,
  Scene,
  Sphere,
  Vector3,
  Vector4,
  type WebGPURenderer,
} from 'three/webgpu'
import {
  Break,
  clamp,
  cos,
  float,
  Fn,
  If,
  int,
  ivec2,
  Loop,
  max,
  min,
  mix,
  normalWorld,
  pmremTexture,
  positionWorld,
  smoothstep,
  step,
  textureLoad,
  uniform,
  uniformArray,
  vec3,
  vec4,
} from 'three/tsl'
import { type Fades, SHADOW_ONLY } from './fade'
import type { Point } from './geometry'
import type { Quality } from './picture'
import { daytime, lampsOutsideAt, Sky, skyColours, throughClouds } from './sky'
import type { Sun } from './sun'

const clamp01 = (value: number) => Math.min(1, Math.max(0, value))

/** The light is taken again when the sun has moved this many degrees. */
const SUN_STEP = 0.25
/** Or when so much more or less of the sky is covered by clouds. */
const CLOUDS_STEP = 0.04
/** The fewest milliseconds between two times, for when a day goes by in a minute. */
const PAUSE = 300
/** When the sun has moved so many degrees at once, the user has jumped in time and must see it now. */
const JUMP = 3
/** The sides of a photo in all directions, and the pixels along each. */
const [SIDES, PHOTO_PIXELS] = [6, 128]
/** In a film, the shadows move with the sun in each frame, instead of a step every now and then. */
const FILM_SUN_STEP = 0.001
const FILM_CLOUDS_STEP = 0.001

/** Pixels on each side of the shadows. */
const SHADOW_PIXELS = 4096
const FILM_SHADOW_PIXELS = 8192

/** The inside of a room, and how it gets its light. */
export interface Room {
  inside: Box3
  /** How the window area is shared between the south, east, north and west side. */
  windows: readonly [south: number, east: number, north: number, west: number]
  /**
   * The lamps follow `setLamps`. Those of a room that are on day and night say so here, and those of
   * a dim one follow the lamps of the largest room, so that it can just be seen.
   */
  lamps?: 'always-on' | 'dim'
}

/** So many rooms can have the light of a room. What is in others gets the light of the sky. */
const MOST_ROOMS = 1024
/** What the shader knows of each room: its two corners with the lamps, and its windows. */
const ROWS = 3

/** What the daylight must know of a building. */
export interface Lit {
  /** The part that matters: shadows are sharp in it, and the first view shows all of it. */
  bounds: Box3
  /** What is in a room gets the light of the room, not that of the sky. */
  rooms: readonly Room[]
  /** A space with lamps that are always on. It also gets the light of the sky. */
  workspace?: Box3
  /** Towards the viewer, level with the ground. The moon shines from there. */
  front?: Point
  /** The lamps outside, which are on when it is dark. No more than `MOST_LAMPS` of them count. */
  lampsOutside?: readonly Point[]
}

const MOST_LAMPS = 4
/** The light of a street lamp on what is one metre below it. */
const STREET_LIGHT = [5.2, 3.3, 1.5] as const

/** The moon is high on the open side of the building, so that a winter night is not black. */
const MOON = { left: 34, up: 40, front: 48, color: [0.5, 0.68, 1] } as const

/** Nothing is inside a box that ends before it begins. */
const NOWHERE = new Box3(new Vector3(1, 1, 1), new Vector3(-1, -1, -1))

/** The light of the lamps on a surface close below them. From the 3D design. */
const LAMP_LIGHT = [1.22, 0.96, 0.67] as const
/** The lamps begin this far from the walls. */
const LAMPS_FROM_WALL = 1.2
/** How strong the lamps of a dim room are. */
const DIM = 0.3
/** The share of the light by day that a room without windows gets from the others. */
const WITHOUT_WINDOWS = 0.4
/** At this many metres from a window, half of its light is left. */
const DAYLIGHT_REACH = 3

/** Lower than this, the sun would throw shadows without end. */
const LOWEST_SUN = 0.17

/**
 * Where the photo is taken that lights all rooms: in the middle of the largest room that gets
 * daylight, and whose lamps go out. In any other, the photo would not follow the day. A dim space is
 * never chosen, because it only stands for one that nobody has described.
 */
export function viewpointIn(rooms: readonly Room[]): Vector3 | null {
  const real = rooms.filter(({ lamps }) => lamps !== 'dim')
  const followDay = real.filter(
    ({ lamps, windows }) => !lamps && windows.some((share) => share > 0),
  )
  const area = ({ inside: { min, max } }: Room) => (max.x - min.x) * (max.z - min.z)
  const [largest] = (followDay.length > 0 ? followDay : real).toSorted((a, b) => area(b) - area(a))
  return largest?.inside.getCenter(new Vector3()) ?? null
}

/**
 * Light from the sun, the moon and the sky, and the light that they and the lamps leave in a room.
 * Both the sky and the lit room are photographed in all directions. The photo of the sky lights
 * what is outside, and the photo of one room what is inside, with one more bounce each time.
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
  /** What the photo of the room is made of, when it is taken one side after another. */
  private readonly sides = new CubeRenderTarget(PHOTO_PIXELS, { type: HalfFloatType })
  private readonly eye = new CubeCamera(0.1, 1000, this.sides)
  /** What is left to do of the photos, a bit in each frame. */
  private steps: (() => void)[] = []
  private readonly skyNode
  private readonly roomNode
  private readonly skyBrightness = uniform(1)
  /** One column for each room. */
  private readonly rooms = new DataTexture(
    new Float32Array(MOST_ROOMS * ROWS * 4),
    MOST_ROOMS,
    ROWS,
    undefined,
    FloatType,
  )
  private readonly roomCount = uniform(0, 'int')
  /** Where the photo of the room is taken. */
  private viewpoint: Vector3 | null = null
  private readonly workspaceFrom = uniform(NOWHERE.min.clone())
  private readonly workspaceTo = uniform(NOWHERE.max.clone())
  /** How strongly the lamps shine where the photo is taken: 0 when they are off, 1 when they are on. */
  private readonly lamps = uniform(0)
  /** The room where that is, by its place in the list. */
  private photographed = 0
  /** How much of the light in the room comes through the windows, from 0 to 1. */
  private readonly daylightShare = uniform(0)
  private readonly moon = new Vector3(0, 1, 0)
  private readonly bounds = new Sphere(new Vector3(), 10)
  private readonly towardsLight = new Vector3(0, 1, 0)
  private readonly lampPlaces = Array.from({ length: MOST_LAMPS }, () => new Vector3())
  private readonly lampsOutside = uniformArray(this.lampPlaces, 'vec3')
  /** How strongly each of them shines, from 0 to 1. */
  private readonly lampsOutsideOn = uniform(new Vector4())
  private lampCount = 0
  private readonly photographedSun = new Vector3()
  private photographedClouds = 0
  private photographedAt = -Infinity
  private outdated = true
  private isFilm = false

  constructor(
    private readonly renderer: WebGPURenderer,
    private readonly scene: Scene,
    private readonly fades: Fades,
  ) {
    this.generator = new PMREMGenerator(renderer)
    this.skyScene.add(this.sky.light)
    this.skyPhoto = this.generator.fromScene(this.skyScene, 0, 1, 1000, { size: PHOTO_PIXELS })
    this.skyNode = pmremTexture(this.skyPhoto.texture)
    this.roomNode = pmremTexture(this.skyPhoto.texture)

    // A little in front of the surface, so that walls get the light of the side they face.
    const at = positionWorld.add(normalWorld.mul(0.05))
    const within = (from: Node<'vec3'>, to: Node<'vec3'>) => {
      const inside = step(from, at).mul(step(at, to))
      return inside.x.mul(inside.y).mul(inside.z)
    }
    const { workspaceFrom, workspaceTo } = this
    // Without a level of its own it would get the one of the photo.
    const inRow = (room: Node<'int'>, row: number) =>
      textureLoad(this.rooms, ivec2(room, row), int(0)) as unknown as Node<'vec4'>
    const findRoom = Fn(() => {
      const found = int(-1).toVar()
      Loop({ start: int(0), end: this.roomCount, type: 'int' }, ({ i }) => {
        const room = i
        If(within(inRow(room, 0).xyz, inRow(room, 1).xyz).greaterThan(0.5), () => {
          found.assign(room)
          Break()
        })
      })
      return found
    })
    const found = findRoom() as unknown as Node<'int'>
    const room = found.greaterThan(0).select(found, int(0))
    const [low, high, windows] = [inRow(room, 0), inRow(room, 1), inRow(room, 2)]
    const [roomFrom, roomTo] = [low.xyz, high.xyz]
    // Below zero is a room that has no lamps of its own.
    const lamps = low.w.lessThan(0).select(this.lamps, low.w).mul(high.w)
    const workLight = lampLight(workspaceFrom, workspaceTo).mul(0.6)
    scene.environmentNode = mix(
      vec3(this.skyNode)
        .mul(this.skyBrightness)
        .add(this.streetLight())
        .add(workLight.mul(within(workspaceFrom, workspaceTo))),
      vec3(this.roomNode)
        .mul(this.daylightAt(roomFrom, roomTo, windows))
        .add(lampLight(roomFrom, roomTo).mul(lamps)),
      step(0, float(found)),
    )

    this.light.castShadow = true
    const { shadow } = this.light
    shadow.mapSize.set(SHADOW_PIXELS, SHADOW_PIXELS)
    shadow.radius = 2.2
    shadow.bias = -0.0005
    shadow.autoUpdate = false
    shadow.camera.layers.enable(SHADOW_ONLY)
    scene.add(this.sky.mesh, this.light, this.light.target)
  }

  /** Gets ready to light a building. */
  fit({ bounds, rooms, workspace, front = [0, 0, 1], lampsOutside = [] }: Lit): void {
    this.lampCount = Math.min(MOST_LAMPS, lampsOutside.length)
    this.lampPlaces.forEach((place, i) => place.set(...(lampsOutside[i] ?? [0, 0, 0])))
    bounds.getBoundingSphere(this.bounds)
    this.setRooms(rooms)
    const left = new Vector3(-front[2], 0, front[0])
    this.moon
      .set(0, MOON.up, 0)
      .addScaledVector(left, MOON.left)
      .addScaledVector(new Vector3(...front), MOON.front)
      .normalize()
    this.workspaceFrom.value.copy((workspace ?? NOWHERE).min)
    this.workspaceTo.value.copy((workspace ?? NOWHERE).max)
    this.refresh()
  }

  /** Sets how strongly the lamps of each room shine, from 0 to 1, in the order given to `fit`. */
  setLamps(levels: readonly number[]): void {
    const data = this.rooms.image.data as Float32Array
    levels.slice(0, this.roomCount.value).forEach((level, i) => {
      data[i * 4 + 3] = level
    })
    this.rooms.needsUpdate = true
    this.lamps.value = levels[this.photographed] ?? 0
  }

  /** Film has sharper shadows, and light that follows the sun in each frame. */
  setQuality(quality: Quality): void {
    this.isFilm = quality === 'film'
    const pixels = this.isFilm ? FILM_SHADOW_PIXELS : SHADOW_PIXELS
    this.light.shadow.mapSize.set(pixels, pixels)
    this.refresh()
  }

  /**
   * Draws the shadows again in the next frame, and leaves the light as it is. It takes a small part of
   * the time that `refresh` does.
   */
  refreshShadow(): void {
    this.light.shadow.needsUpdate = true
  }

  /** Call this when something that throws a shadow or gives light has changed. */
  refresh(): void {
    this.outdated = true
  }

  /**
   * Follows the sun and the clouds, which cover from 0 to 1 of the sky. The costly part waits until
   * they have changed enough.
   */
  update(sun: Sun, clouds: number, now: number): void {
    const { altitude, direction } = sun
    this.sky.set(sun, clouds)
    const day = daytime.value
    const lampsOn = lampsOutsideAt(day)
    this.lampsOutsideOn.value.fromArray(
      Array.from({ length: MOST_LAMPS }, (_, i) => (i < this.lampCount ? lampsOn : 0)),
    )
    const moon = clamp01((-altitude - 5) / 5)
    // By day the lamps give about half of the light.
    this.daylightShare.value = day * (1 - 0.5 * this.lamps.value)
    this.exposure = 1.3 + (1.06 - 1.3) * day
    // The picture is as bright under clouds, as it would be for an eye.
    this.skyBrightness.value = 0.55 + (0.35 + 0.5 * clouds) * day + 0.65 * moon * (1 - 0.4 * clouds)
    if (moon > 0) {
      this.light.color.setRGB(...MOON.color)
      this.light.intensity = moon * 0.85 * (1 - 0.6 * clouds)
      this.towardsLight.copy(this.moon)
    } else {
      const { sun: colour, strength } = skyColours(altitude)
      this.light.color.copy(colour satisfies Color)
      this.light.intensity =
        clamp01((altitude + 0.6) / 3) * (2.6 + strength) * throughClouds(clouds)
      this.towardsLight.set(direction[0], Math.max(direction[1], LOWEST_SUN), direction[2])
      this.towardsLight.normalize()
    }

    const sunNow = new Vector3(...direction)
    const moved = (sunNow.angleTo(this.photographedSun) * 180) / Math.PI
    const [sunStep, cloudsStep, pause] = this.isFilm
      ? [FILM_SUN_STEP, FILM_CLOUDS_STEP, 0]
      : [SUN_STEP, CLOUDS_STEP, PAUSE]
    const isJump = moved > JUMP
    const isAsBefore = moved < sunStep && Math.abs(clouds - this.photographedClouds) < cloudsStep
    const isDue = !isAsBefore && now - this.photographedAt >= pause
    // Photos that are begun are finished first, but nobody waits for them after a jump.
    if (!this.outdated && (!isDue || (!isJump && this.steps.length > 0))) {
      this.steps.shift()?.()
      return
    }
    this.photographedSun.copy(sunNow)
    this.photographedClouds = clouds
    this.photographedAt = now
    this.placeShadow()
    if (this.outdated || isJump || this.isFilm) this.photograph(this.outdated ? 2 : 1)
    else this.steps = this.stepsOfPhotograph()
    this.outdated = false
  }

  /** The light of the lamps outside. They throw no shadows. */
  private streetLight(): Node<'vec3'> {
    const at = positionWorld
    const strengths = this.lampsOutsideOn
    const each = [strengths.x, strengths.y, strengths.z, strengths.w].map((on, i) => {
      const lamp = this.lampsOutside.element(int(i)) as unknown as Node<'vec3'>
      const towards = lamp.sub(at)
      const squared = max(towards.dot(towards), 0.3)
      const direction = towards.div(squared.sqrt())
      const facing = clamp(normalWorld.dot(direction).mul(0.8).add(0.2), 0, 1)
      // The shade over it lets no light go up.
      const below = smoothstep(-0.05, 0.35, direction.y)
      return on.mul(facing).mul(below).div(squared.mul(0.35).add(0.65))
    })
    const [first, ...others] = each
    const all = others.reduce((sum, one) => sum.add(one), first ?? float(0))
    return vec3(...STREET_LIGHT).mul(all)
  }

  /**
   * How much brighter than its mean the light from the windows is here. The photo of the room is
   * taken in its middle, but close to a window there is more light, and far away from all less.
   */
  private daylightAt(from: Node<'vec3'>, to: Node<'vec3'>, windows: Node<'vec4'>) {
    const at = positionWorld
    const away = max(vec4(to.z.sub(at.z), to.x.sub(at.x), at.z.sub(from.z), at.x.sub(from.x)), 0)
    const left = vec4(1).div(away.div(DAYLIGHT_REACH).pow(2).add(1))
    const fromWindows = left.dot(windows).mul(1.7).add(0.15)
    const hasWindows = step(0.001, windows.dot(vec4(1)))
    // Only a little daylight reaches a room without windows.
    return mix(float(1), mix(WITHOUT_WINDOWS, fromWindows, hasWindows), this.daylightShare)
  }

  /** Tells the shader where the rooms are, and chooses where the photo is taken. */
  private setRooms(rooms: readonly Room[]): void {
    const data = this.rooms.image.data as Float32Array
    const known = rooms.slice(0, MOST_ROOMS)
    known.forEach(({ inside: { min, max }, windows, lamps }, i) => {
      const [isOn, strength] = [lamps === 'always-on' ? 1 : -1, lamps === 'dim' ? DIM : 1]
      data.set([...min.toArray(), isOn], i * 4)
      data.set([...max.toArray(), strength], (MOST_ROOMS + i) * 4)
      data.set(windows, (2 * MOST_ROOMS + i) * 4)
    })
    this.rooms.needsUpdate = true
    this.roomCount.value = known.length
    const viewpoint = (this.viewpoint = viewpointIn(known))
    const isThere = ({ inside }: Room) => viewpoint !== null && inside.containsPoint(viewpoint)
    this.photographed = Math.max(0, known.findIndex(isThere))
  }

  private placeShadow(): void {
    const { center, radius } = this.bounds
    const { shadow, target } = this.light
    const reach = radius * 3
    this.light.position.copy(center).addScaledVector(this.towardsLight, reach)
    target.position.copy(center)
    // The stage has worked out all places before this. The shadow is drawn from where these two are in
    // the world, and then not again until the sun has moved on.
    this.light.updateMatrixWorld()
    target.updateMatrixWorld()
    const { camera } = shadow
    camera.left = camera.bottom = -radius
    camera.right = camera.top = radius
    camera.near = 0.1
    camera.far = reach * 2
    camera.updateProjectionMatrix()
    // As wide as one or two pixels of the shadow, whatever the size of the building.
    shadow.normalBias = (radius / shadow.mapSize.width) * 4
    shadow.needsUpdate = true
  }

  private photographSky(): void {
    const options = { size: PHOTO_PIXELS, renderTarget: this.skyPhoto }
    this.generator.fromScene(this.skyScene, 0, 1, 1000, options)
  }

  /**
   * The same as `photograph`, but a bit in each frame. All at once takes longer than there is for a
   * frame, and with the sun moving on at 60x, the picture would then halt every second.
   */
  private stepsOfPhotograph(): (() => void)[] {
    const { eye, generator, sides, viewpoint } = this
    const sky = () => {
      this.photographSky()
    }
    if (!viewpoint) return [sky]
    const all = Array.from({ length: SIDES }, (_, side) => () => {
      this.fades.whileSolid(() => {
        this.photographSide(side)
      })
    })
    eye.position.copy(viewpoint)
    eye.updateMatrixWorld()
    const develop = () => {
      this.roomPhoto = generator.fromCubemap(sides.texture, this.roomPhoto)
      this.roomNode.value = this.roomPhoto.texture
    }
    return [sky, ...all, develop]
  }

  private photographSide(side: number): void {
    const { eye, renderer, scene, sides } = this
    if (eye.coordinateSystem !== renderer.coordinateSystem) {
      eye.coordinateSystem = renderer.coordinateSystem
      eye.updateCoordinateSystem()
    }
    const camera = eye.children[side]
    if (!(camera instanceof PerspectiveCamera)) return
    renderer.setRenderTarget(sides, side)
    renderer.render(scene, camera)
    renderer.setRenderTarget(null)
  }

  private photograph(bounces: number): void {
    const { generator, renderer, scene } = this
    this.steps = []
    this.photographSky()
    const position = this.viewpoint
    if (!position) return
    this.fades.whileSolid(() => {
      for (let bounce = 0; bounce < bounces; bounce++) {
        this.roomPhoto = generator.fromScene(scene, 0, 0.1, 1000, {
          size: PHOTO_PIXELS,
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

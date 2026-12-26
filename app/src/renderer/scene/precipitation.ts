import { type Box3, Group, type Node, Sprite, SpriteNodeMaterial, Vector3 } from 'three/webgpu'
import {
  cos,
  float,
  hash,
  instanceIndex,
  length,
  min,
  mod,
  modelViewMatrix,
  sin,
  smoothstep,
  step,
  uniform,
  uv,
  varying,
  vec2,
  vec3,
  vec4,
} from 'three/tsl'

const FLAKES = 3600
const DROPS = 4200
/** The space in which it falls, around the building. */
const SPACE = { width: 72, height: 30, depth: 60 }
/** A drop falls this many metres in a second, less than a real one, so that the eye can follow. */
const DROP_SPEED = 11
/** The share of the wind that they follow. Close to the ground it is weaker. */
const IN_WIND: Readonly<Record<Kind, number>> = { snow: 0.18, rain: 0.45 }

/** What falls, and how it looks. */
export interface Falling {
  /** How hard it snows and rains, each from 0 to 1. */
  snow: number
  rain: number
  /** In m/s. */
  wind: number
  /** From 0 to 1. At night, what falls is hardly lit. */
  daylight: number
}

type Kind = 'snow' | 'rain'

/** Snow and rain that fall around the building, and never through what is in `dry`. */
export class Precipitation {
  readonly object = new Group()
  /** The seconds that have passed, and how far the wind has gone, in metres. */
  private readonly time = uniform(0)
  private readonly drift = uniform(0)
  private readonly slant = uniform(0)
  private readonly brightness = uniform(1)
  private readonly strength = { snow: uniform(0), rain: uniform(0) }
  private readonly sprites: Readonly<Record<Kind, Sprite>>

  constructor(
    private readonly middle: Vector3,
    private readonly dry: readonly Box3[],
    private readonly lessMotion: () => boolean,
  ) {
    this.sprites = { snow: this.create('snow', FLAKES), rain: this.create('rain', DROPS) }
    this.object.add(this.sprites.snow, this.sprites.rain)
  }

  /** Without time, everything is drawn once, so that no shader has to be made later. */
  update(seconds: number, { snow, rain, wind, daylight }: Falling): void {
    this.sprites.snow.visible = snow > 0 || seconds === 0
    this.sprites.rain.visible = rain > 0 || seconds === 0
    this.strength.snow.value = snow * 0.85
    this.strength.rain.value = rain * 0.6
    this.brightness.value = 0.25 + 0.75 * daylight
    const passed = seconds * (this.lessMotion() ? 0.3 : 1)
    this.time.value += passed
    this.drift.value += passed * wind
    this.slant.value = (wind * IN_WIND.rain) / DROP_SPEED
  }

  /** Has everything in the air where it was at first. */
  restart(): void {
    this.time.value = this.drift.value = 0
  }

  dispose(): void {
    for (const { material } of Object.values(this.sprites)) material.dispose()
  }

  private create(kind: Kind, count: number): Sprite {
    const isSnow = kind === 'snow'
    const index = float(instanceIndex)
    const random = (salt: number) => hash(index.add(salt * count))
    const size = random(3).mul(0.9).add(0.5)
    const { time, drift } = this
    const start = vec3(random(0), random(1), random(2)).sub(vec3(0.5, 0, 0.5))
    const from = start.mul(vec3(SPACE.width, SPACE.height, SPACE.depth))
    const speed = isSnow ? size.mul(0.55) : size.mul(0.3).add(0.7).mul(DROP_SPEED)
    const height = mod(from.y.sub(time.mul(speed)), SPACE.height)
    const half = SPACE.width / 2
    // What the wind carries out on one side comes in on the other.
    const carried = mod(from.x.add(drift.mul(IN_WIND[kind])).add(half), SPACE.width).sub(half)
    const sway = vec2(
      sin(time.mul(0.35).mul(size).add(from.z)).mul(0.9),
      cos(time.mul(0.3).add(from.x.mul(0.4))).mul(0.6),
    ).mul(isSnow ? 1 : 0)
    const at = vec3(carried.add(sway.x), height.sub(2), from.z.add(sway.y)).add(vec3(this.middle))

    let outside: Node<'float'> = float(1)
    for (const { min: low, max: high } of this.dry) {
      const inside = step(vec3(low), at).mul(step(at, vec3(high)))
      outside = outside.mul(inside.x.mul(inside.y).mul(inside.z).oneMinus())
    }
    const appears = smoothstep(SPACE.height - 2, SPACE.height - 6, height)
    // A flake close to the eye would cover half of the picture.
    const away = modelViewMatrix.mul(vec4(at, 1)).z.negate()
    const seen = varying(
      outside.mul(appears).mul(smoothstep(4, 14, away)),
    ) as unknown as Node<'float'>

    const material = new SpriteNodeMaterial({ transparent: true, depthWrite: false })
    material.positionNode = at
    material.scaleNode = isSnow ? size.mul(0.06) : vec2(0.028, size.mul(0.9))
    if (!isSnow) material.rotationNode = this.slant.negate()
    material.colorNode = vec3(0.9, 0.94, 1).mul(this.brightness)
    const place = uv().sub(0.5)
    const shape = isSnow
      ? smoothstep(0.5, 0.1, length(place))
      : smoothstep(0.5, 0.3, place.x.abs()).mul(smoothstep(0.5, 0, place.y.abs()))
    material.opacityNode = min(shape.mul(seen).mul(this.strength[kind]), 1)

    const sprite = new Sprite(material)
    sprite.count = count
    sprite.frustumCulled = false
    sprite.renderOrder = 3
    // Clicks are for what is behind it.
    sprite.raycast = () => undefined
    return sprite
  }
}

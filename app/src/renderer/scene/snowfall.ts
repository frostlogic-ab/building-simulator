import { type Box3, type Node, Sprite, SpriteNodeMaterial, Vector3 } from 'three/webgpu'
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
  vec3,
  vec4,
} from 'three/tsl'

const FLAKES = 3000
/** The space in which snow falls, around the building. */
const SPACE = { width: 68, height: 30, depth: 56 }

/** Snow that falls around the building, and never through what is in `dry`. */
export class Snowfall {
  readonly object: Sprite
  private readonly seconds = uniform(0)
  private readonly strength = uniform(0)
  private readonly brightness = uniform(1)

  constructor(
    middle: Vector3,
    dry: readonly Box3[],
    private readonly lessMotion: () => boolean,
  ) {
    const index = float(instanceIndex)
    const random = (salt: number) => hash(index.add(salt * FLAKES))
    const size = random(3).mul(0.9).add(0.5)
    const time = this.seconds
    const start = vec3(random(0), random(1), random(2)).sub(vec3(0.5, 0, 0.5))
    const from = start.mul(vec3(SPACE.width, SPACE.height, SPACE.depth))
    const height = mod(from.y.sub(time.mul(size).mul(0.55)), SPACE.height)
    const at = vec3(
      from.x.add(sin(time.mul(0.35).mul(size).add(from.z)).mul(0.9)),
      height.sub(2),
      from.z.add(cos(time.mul(0.3).add(from.x.mul(0.4))).mul(0.6)),
    ).add(vec3(middle))

    let outside: Node<'float'> = float(1)
    for (const { min: low, max: high } of dry) {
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
    material.scaleNode = size.mul(0.045)
    material.colorNode = vec3(0.9, 0.94, 1).mul(this.brightness)
    const round = smoothstep(0.5, 0.1, length(uv().sub(0.5)))
    material.opacityNode = min(round.mul(seen).mul(this.strength), 1)

    this.object = new Sprite(material)
    this.object.count = FLAKES
    this.object.frustumCulled = false
    this.object.renderOrder = 3
    // Clicks are for what is behind the snow.
    this.object.raycast = () => undefined
  }

  /** `amount` is from 0 to 1, and `daylight` too: at night the flakes are hardly lit. */
  update(seconds: number, amount: number, daylight: number): void {
    this.object.visible = amount > 0
    this.strength.value = amount * 0.85
    this.brightness.value = 0.25 + 0.75 * daylight
    this.seconds.value += seconds * (this.lessMotion() ? 0.3 : 1)
  }

  dispose(): void {
    this.object.material.dispose()
  }
}

import {
  Box3,
  type Color,
  DirectionalLight,
  PMREMGenerator,
  type CubeRenderTarget,
  Scene,
  Sphere,
  Vector3,
  type WebGPURenderer,
} from 'three/webgpu'
import { mix, normalWorld, pmremTexture, positionWorld, step, uniform, vec3 } from 'three/tsl'
import { type Fades, SHADOW_ONLY } from './fade'
import { Sky, skyColours } from './sky'
import type { Sun } from './sun'

const clamp01 = (value: number) => Math.min(1, Math.max(0, value))

/** The light is taken again when the sun has moved this many degrees. */
const SUN_STEP = 0.25
/** The fewest milliseconds between two times, for when a day goes by in a minute. */
const PAUSE = 300

/** The moon is high on the open side of the building, so that a winter night is not black. */
const MOON = { direction: new Vector3(-34, 40, 48).normalize(), color: [0.5, 0.68, 1] } as const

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
  // Nothing is inside a room that ends before it begins.
  private readonly roomFrom = uniform(new Vector3(1, 1, 1))
  private readonly roomTo = uniform(new Vector3(-1, -1, -1))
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
    const inside = step(this.roomFrom, at).mul(step(at, this.roomTo))
    scene.environmentNode = mix(
      vec3(this.skyNode).mul(this.skyBrightness),
      vec3(this.roomNode),
      inside.x.mul(inside.y).mul(inside.z),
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

  /** Shadows are sharp within `bounds`. `room` is the inside of the room with its own light. */
  fit(bounds: Box3, room?: Box3): void {
    bounds.getBoundingSphere(this.bounds)
    const inside = room ?? new Box3(new Vector3(1, 1, 1), new Vector3(-1, -1, -1))
    this.roomFrom.value.copy(inside.min)
    this.roomTo.value.copy(inside.max)
    this.refresh()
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
    this.exposure = 1.3 + (1.06 - 1.3) * day
    this.skyBrightness.value = 0.55 + 0.35 * day + 0.65 * moon
    if (moon > 0) {
      this.light.color.setRGB(...MOON.color)
      this.light.intensity = moon * 0.85
      this.towardsLight.copy(MOON.direction)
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

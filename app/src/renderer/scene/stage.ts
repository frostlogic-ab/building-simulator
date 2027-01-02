import {
  InstancedMesh,
  Mesh,
  type Object3D,
  Scene,
  type Vector3,
  WebGPURenderer,
} from 'three/webgpu'
import { CameraRig } from './camera'
import { Daylight, type Lit } from './daylight'
import { Fades } from './fade'
import { createPicture, type Focus, type Picture, type Quality } from './picture'
import { Resolution } from './resolution'
import { sunOverStockholm } from './sun'

/** What stands on the stage. */
export interface Content extends Lit {
  object: Object3D
}

export interface StageOptions {
  /** Draws with WebGL 2 even where WebGPU works. */
  forceWebGL: boolean
}

/** The most pixels of a frame at full resolution. More cost a lot and are hard to see. */
const MOST_PIXELS = 2560 * 1440

/** The size of a picture, in pixels. */
export interface PictureSize {
  readonly width: number
  readonly height: number
}

/**
 * The size of a film for what is measured in CSS pixels, such as the names in the picture. They
 * take the same share of it whatever its resolution.
 */
export const FILM_LAYOUT: PictureSize = { width: 1920, height: 1080 }

/** The 3D view: a canvas with a renderer, a camera, daylight, and the loop that draws them. */
export class Stage {
  readonly scene = new Scene()
  private readonly overlay = new Scene()
  readonly rig: CameraRig
  readonly fades: Fades
  private readonly daylight: Daylight
  private readonly resolution = new Resolution()
  private readonly picture: Picture
  private readonly sizes: ResizeObserver
  private readonly listeners = new Set<(seconds: number) => void>()
  private readonly cutListeners = new Set<() => void>()
  // Asked each time, because the user can change it while the app is open.
  private readonly motion = matchMedia('(prefers-reduced-motion: reduce)')
  private content: Content | null = null
  private sun = sunOverStockholm('2026-01-12T12:00:00')
  /** How much of the sky they cover, from 0 to 1. */
  private clouds = 0
  private quality: Quality = 'live'
  private isPreparing = false
  private request = 0
  private last: number | null = null
  /** The time in the film that is being exported, in milliseconds. */
  private filmTime: number | null = null
  /** What is sharp. `null` is everything. */
  focus: Focus | null = null

  private constructor(
    private readonly canvas: HTMLCanvasElement,
    readonly renderer: WebGPURenderer,
  ) {
    const lessMotion = () => this.lessMotion
    this.fades = new Fades(lessMotion)
    this.rig = new CameraRig(canvas, lessMotion)
    this.daylight = new Daylight(renderer, this.scene, this.fades)
    this.picture = createPicture(renderer, this.scene, this.overlay, this.rig.camera)
    this.sizes = new ResizeObserver(() => {
      this.resize()
    })
    this.sizes.observe(canvas)
    document.addEventListener('visibilitychange', this.onVisibility)
    // Each frame draws the scenes more than once, and nothing moves in between: see `draw`.
    for (const scene of [this.scene, this.overlay]) {
      scene.matrixWorldAutoUpdate = false
      // Or it would let everything in it work out again where it is.
      scene.matrixAutoUpdate = false
    }
    this.resize()
  }

  static async create(canvas: HTMLCanvasElement, { forceWebGL }: StageOptions): Promise<Stage> {
    const renderer = new WebGPURenderer({
      canvas,
      antialias: false,
      powerPreference: 'high-performance',
      forceWebGL,
    })
    renderer.shadowMap.enabled = true
    // Frames are counted in draw(), so that a film can be drawn slower than it plays.
    renderer.frameAutoUpdate = false
    await renderer.init()
    return new Stage(canvas, renderer)
  }

  get rendererName(): 'WebGPU' | 'WebGL 2' {
    return 'isWebGPUBackend' in this.renderer.backend ? 'WebGPU' : 'WebGL 2'
  }

  /**
   * Whether the frame that is drawn now only makes shaders. Nobody sees it, and everything must be in it.
   * The first frame of a shot takes no time either, but is seen.
   */
  get isMakingShaders(): boolean {
    return this.isPreparing
  }

  /** Whether it draws in Film quality, which may take any time and leaves nothing out. */
  get isFilmQuality(): boolean {
    return this.quality === 'film'
  }

  /** The share of the full resolution that this computer draws smoothly, from 0 to 1. */
  get resolutionScale(): number {
    return this.resolution.scale
  }

  /**
   * The time of the frame that is drawn, in milliseconds. It is that of `performance.now()`, except
   * while a film is exported: then it goes on evenly, however long a frame takes.
   */
  get now(): number {
    return this.filmTime ?? performance.now()
  }

  /**
   * Whether the user wants less movement. A film that is exported is for others, and has all of it.
   * Whatever moves on the stage must ask this, and not the browser.
   */
  get lessMotion(): boolean {
    return this.motion.matches && this.filmTime === null
  }

  /**
   * Draws in Film quality and in this size from now on, and only when `drawFilm` is called. What the
   * canvas looks like on the page does not matter for that. A draft has the quality of the live view.
   */
  beginFilm({ width, height }: PictureSize, isDraft = false): void {
    this.stop()
    this.filmTime = performance.now()
    this.setQuality(isDraft ? 'live' : 'film')
    this.renderer.setSize(width, height, false)
    this.rig.setSize(FILM_LAYOUT.width, FILM_LAYOUT.height)
  }

  /** Draws the frame that comes so many seconds after the one before it, in film time. */
  drawFilm(seconds: number): void {
    if (this.filmTime === null) return
    this.filmTime += seconds * 1000
    this.draw(seconds)
  }

  /** Draws by itself again, as before the film. */
  endFilm(): void {
    if (this.filmTime === null) return
    this.filmTime = null
    this.setQuality('live')
    this.resolution.restart()
    this.resize()
    this.start()
  }

  /**
   * Puts `content` on the stage in place of what was there. All its shaders are made here, so that
   * nothing has to wait for one later.
   */
  show(content: Content): void {
    if (this.content) {
      const { object } = this.content
      this.fades.forget(object)
      this.scene.remove(object)
      object.traverse((part) => {
        if (part instanceof Mesh) (part as Mesh).geometry.dispose()
        if (part instanceof InstancedMesh) part.dispose()
      })
    }
    this.content = content
    this.scene.add(content.object)
    this.fades.prepare(content.object)
    this.daylight.fit(content)
    this.makeShaders()
  }

  /** Adds something that stays when `show` changes the content. Its shaders are made here too. */
  add(object: Object3D): void {
    this.scene.add(object)
    this.fades.prepare(object)
    this.daylight.refresh()
    this.makeShaders()
  }

  /**
   * Adds something that only helps the user, such as the place for new equipment. It throws no
   * shadow and never fades. Its shaders are made here, and then it is hidden.
   */
  addGuide(object: Object3D): void {
    this.scene.add(object)
    this.makeShaders()
    object.visible = false
  }

  /**
   * Adds something that is drawn over the scene with exactly the colours of its materials, whatever
   * the light. Its shaders are made here too. It hides behind solid things only if its materials
   * look at `depth`.
   */
  addOver(object: Object3D): void {
    this.overlay.add(object)
    this.makeShaders()
  }

  /** Takes away what `add` has put there. It can be added again. */
  remove(object: Object3D): void {
    this.fades.forget(object)
    this.scene.remove(object)
  }

  /** The depth of the solid things on the stage, for materials in the overlay. */
  get depth(): Picture['depth'] {
    return this.picture.depth
  }

  /** Dims the sky, from 0, not at all, to 1. The light that it gives stays the same. */
  setSkyDim(amount: number): void {
    this.daylight.sky.brightness.value = 1 - amount
  }

  /**
   * Sets the sun for a local standard time without a time zone, as the core sends it, and how much
   * of the sky is covered by clouds, from 0 to 1.
   */
  setSky(time: string, clouds: number): void {
    this.sun = sunOverStockholm(time)
    this.clouds = clouds
  }

  /** Sets how strongly the lamps light each room, from 0 to 1, in the order that `show` has them. */
  setLamps(levels: readonly number[]): void {
    this.daylight.setLamps(levels)
  }

  /** Call this when something that throws a shadow or gives light has moved or changed. */
  refreshLight(): void {
    this.daylight.refresh()
  }

  /** Call this when something small has moved whose shadow is seen, such as a person who gets up. */
  refreshShadow(): void {
    this.daylight.refreshShadow()
  }

  /**
   * Calls `listener` before each frame, with the seconds since the one before. They are 0 in a frame
   * that only makes shaders, and in the first one of a shot in a film.
   */
  onFrame(listener: (seconds: number) => void): () => void {
    this.listeners.add(listener)
    return () => this.listeners.delete(listener)
  }

  /**
   * Where the camera is, and how large a metre looks from a metre away, in pixels of the page. That is
   * `null` in a film, where nothing is too small to be drawn.
   */
  get sight(): [eye: Vector3, pixels: number | null] {
    const { camera } = this.rig
    const pixels = this.canvas.clientHeight / (2 * Math.tan((camera.fov * Math.PI) / 360))
    return [camera.position, this.isFilmQuality ? null : pixels]
  }

  /**
   * Calls `listener` at each cut. What goes on for as long as the app is open, such as a fan that
   * turns, begins again there. So a shot looks the same each time.
   */
  onCut(listener: () => void): () => void {
    this.cutListeners.add(listener)
    return () => this.cutListeners.delete(listener)
  }

  /** Makes a cut: everything that fades or moves to its place arrives there at once. */
  settle(): void {
    const long = 5
    this.rig.settle()
    this.fades.tick(long)
    for (const listener of this.listeners) listener(long)
    for (const listener of this.cutListeners) listener()
  }

  start(): void {
    if (this.request === 0) this.request = requestAnimationFrame(this.loop)
  }

  stop(): void {
    cancelAnimationFrame(this.request)
    this.request = 0
    this.last = null
  }

  dispose(): void {
    this.stop()
    this.sizes.disconnect()
    document.removeEventListener('visibilitychange', this.onVisibility)
    this.rig.dispose()
    void this.renderer.dispose()
  }

  private readonly loop = (now: number) => {
    this.request = requestAnimationFrame(this.loop)
    const duration = this.last === null ? 0 : now - this.last
    this.last = now
    if (duration > 0 && this.resolution.add(duration)) this.resize()
    // After a long pause things go on where they were, instead of jumping.
    this.draw(Math.min(duration / 1000, 0.1))
  }

  private readonly onVisibility = () => {
    this.last = null
    this.resolution.restart()
  }

  private draw(seconds: number): void {
    this.renderer.updateFrame(seconds)
    this.rig.tick(seconds)
    this.daylight.sky.follow(this.rig.camera.position)
    this.fades.tick(seconds)
    // While shaders are made, all of it must be in the picture.
    if (!this.isPreparing) {
      const { height } = this.filmTime === null ? { height: this.canvas.clientHeight } : FILM_LAYOUT
      // A film can have far more pixels than its layout, and any time to draw them.
      this.fades.leaveOutTiny(this.rig.camera, height, this.isFilmQuality)
    }
    for (const listener of this.listeners) listener(seconds)
    this.scene.updateMatrixWorld()
    this.overlay.updateMatrixWorld()
    this.daylight.update(this.sun, this.clouds, this.now)
    this.picture.draw(this.daylight.exposure, this.focus)
  }

  private makeShaders(): void {
    const hidden: Object3D[] = []
    this.scene.traverse((object) => {
      if (!object.frustumCulled) return
      object.frustumCulled = false
      hidden.push(object)
    })
    this.isPreparing = true
    try {
      this.fades.whileAllShown(() => {
        this.draw(0)
      })
    } finally {
      this.isPreparing = false
    }
    for (const object of hidden) object.frustumCulled = true
    this.resolution.restart()
    this.last = null
  }

  private setQuality(quality: Quality): void {
    this.quality = quality
    this.picture.setQuality(quality)
    this.daylight.setQuality(quality)
  }

  private resize(): void {
    // A film keeps its size, whatever happens to the window.
    if (this.filmTime !== null) return
    const { clientWidth, clientHeight } = this.canvas
    if (clientWidth === 0 || clientHeight === 0) return
    const full = Math.min(devicePixelRatio, Math.sqrt(MOST_PIXELS / (clientWidth * clientHeight)))
    const scale = full * this.resolution.scale
    this.renderer.setSize(
      Math.max(1, Math.round(clientWidth * scale)),
      Math.max(1, Math.round(clientHeight * scale)),
      false,
    )
    this.rig.setSize(clientWidth, clientHeight)
  }
}

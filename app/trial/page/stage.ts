import { PerspectiveCamera, WebGPURenderer } from 'three/webgpu'
import { type CameraView, focusDistance } from './camera-path'
import { createPicture, type Picture, type Quality } from './picture'
import { createPlantRoom, type PlantRoom } from './scene/plant-room'

/** The plant room, a camera and a canvas. Draws one frame at a time, when asked to. */
export class Stage {
  private constructor(
    readonly renderer: WebGPURenderer,
    readonly camera: PerspectiveCamera,
    private readonly room: PlantRoom,
    private readonly picture: Picture,
  ) {}

  static async create(canvas: HTMLCanvasElement, forceWebGL: boolean): Promise<Stage> {
    const renderer = new WebGPURenderer({
      canvas,
      antialias: false,
      powerPreference: 'high-performance',
      forceWebGL,
    })
    renderer.shadowMap.enabled = true
    // The export draws faster or slower than the screen, so frames are counted in draw().
    renderer.frameAutoUpdate = false
    await renderer.init()
    const camera = new PerspectiveCamera(36, 16 / 9, 0.1, 40)
    const room = await createPlantRoom(renderer)
    const picture = createPicture(renderer, room.scene, camera)
    return new Stage(renderer, camera, room, picture)
  }

  get rendererName(): 'WebGPU' | 'WebGL 2' {
    return 'isWebGPUBackend' in this.renderer.backend ? 'WebGPU' : 'WebGL 2'
  }

  get resolution(): string {
    const { width, height } = this.renderer.domElement
    return `${String(width)} x ${String(height)}`
  }

  setQuality(quality: Quality): void {
    this.picture.setQuality(quality)
  }

  setSize(width: number, height: number): void {
    this.renderer.setSize(width, height, false)
    this.camera.aspect = width / height
    this.camera.updateProjectionMatrix()
  }

  look({ position, target }: CameraView): void {
    this.camera.position.set(...position)
    this.camera.lookAt(...target)
  }

  /** Draws the room as it is after `seconds`, `step` seconds after the frame before. */
  draw(seconds: number, step: number, focus: number): void {
    this.renderer.updateFrame(step)
    this.room.setTime(seconds)
    this.picture.draw(focus)
  }

  drawView(view: CameraView, seconds: number, step: number): void {
    this.look(view)
    this.draw(seconds, step, focusDistance(view))
  }
}

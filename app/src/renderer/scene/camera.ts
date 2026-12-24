import { type Box3, PerspectiveCamera, Spherical, Vector3 } from 'three/webgpu'
import { OrbitControls } from 'three/addons/controls/OrbitControls.js'
import type { Point } from './geometry'

/** Where the camera is and what it looks at. */
export interface View {
  position: Point
  target: Point
}

/** The room that panels take at the edges of the picture, in CSS pixels. */
export interface Insets {
  left: number
  right: number
  top: number
  bottom: number
}

const NO_INSETS: Insets = { left: 0, right: 0, top: 0, bottom: 0 }

/** A panel never leaves less than this many pixels for the scene when a view is chosen. */
const LEAST_FREE = 200

const FLIGHT_SECONDS = 1.6

export interface Flight {
  /** With 0, it goes there at once. */
  seconds?: number
  /** The room to leave free on both sides of the box, in CSS pixels. */
  beside?: number
  /** The camera comes no closer to the middle of the box than this, in metres. */
  closest?: number
}

const mix = (a: number, b: number, t: number) => a + (b - a) * t

/** Starts and ends gently. */
const ease = (t: number) => (t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2)

/**
 * The view when `share` of a flight is done. The camera goes round the target instead of straight
 * through what is there, and takes the shorter way.
 */
export function viewDuring(from: View, to: View, share: number): View {
  if (share <= 0) return from
  if (share >= 1) return to
  const around = ({ position, target }: View) =>
    new Spherical().setFromVector3(new Vector3(...position).sub(new Vector3(...target)))
  const [start, end] = [around(from), around(to)]
  let turn = end.theta - start.theta
  if (turn > Math.PI) turn -= 2 * Math.PI
  if (turn < -Math.PI) turn += 2 * Math.PI
  const target = new Vector3(...from.target).lerp(new Vector3(...to.target), share)
  // Equal steps in how large things look, not in metres.
  const radius = Math.exp(mix(Math.log(start.radius), Math.log(end.radius), share))
  const position = new Vector3()
    .setFromSpherical(
      new Spherical(radius, mix(start.phi, end.phi, share), start.theta + turn * share),
    )
    .add(target)
  return { position: position.toArray(), target: target.toArray() }
}

/**
 * How far from the middle of `box` the camera must be, towards `direction`, for all of the box to
 * be between the panels.
 */
export function distanceToFit(
  box: Box3,
  direction: Point,
  fieldOfView: number,
  size: { width: number; height: number },
  insets: Insets = NO_INSETS,
): number {
  const width = Math.max(LEAST_FREE, size.width - insets.left - insets.right)
  const height = Math.max(LEAST_FREE, size.height - insets.top - insets.bottom)
  // The field of view is that of the whole height, and the free part of it is narrower.
  const perPixel = Math.tan((fieldOfView * Math.PI) / 360) / size.height
  const backwards = new Vector3(...direction).normalize()
  const right = new Vector3(0, 1, 0).cross(backwards).normalize()
  const up = new Vector3().crossVectors(backwards, right)
  const half = box.getSize(new Vector3()).multiplyScalar(0.5)
  const corners = [-1, 1].flatMap((x) =>
    [-1, 1].flatMap((y) => [-1, 1].map((z) => new Vector3(x, y, z).multiply(half))),
  )
  return Math.max(
    ...corners.map((corner) => {
      const wide = Math.abs(corner.dot(right)) / (width * perPixel)
      const high = Math.abs(corner.dot(up)) / (height * perPixel)
      return corner.dot(backwards) + Math.max(wide, high)
    }),
  )
}

/** A place in the picture, in CSS pixels from its upper left corner. */
export interface Spot {
  x: number
  y: number
}

const projected = new Vector3()

/** Where the camera sees `at` in a picture of this size. `null` for what is behind the camera. */
export function spotOf(
  at: Vector3,
  camera: PerspectiveCamera,
  size: { width: number; height: number },
): Spot | null {
  const { x, y, z } = projected.copy(at).project(camera)
  if (z > 1) return null
  return { x: ((x + 1) / 2) * size.width, y: ((1 - y) / 2) * size.height }
}

/** The camera: orbit, pan and zoom in the hands of the user, and flights to a view. */
export class CameraRig {
  readonly camera = new PerspectiveCamera(30, 1, 0.1, 900)
  private readonly controls: OrbitControls
  private flight: { from: View; to: View; seconds: number; done: number } | null = null
  private size = { width: 1, height: 1 }
  private insets = NO_INSETS
  /** Follows `insets` smoothly, when a panel opens or closes. */
  private shownInsets = NO_INSETS

  constructor(
    canvas: HTMLCanvasElement,
    private readonly lessMotion: () => boolean,
  ) {
    this.camera.position.set(0, 2, 10)
    const controls = new OrbitControls(this.camera, canvas)
    controls.dampingFactor = 0.06
    controls.rotateSpeed = 0.55
    controls.panSpeed = 0.7
    controls.zoomToCursor = true
    controls.minDistance = 0.8
    controls.maxDistance = 130
    // A little below the horizon, to look up under a ceiling.
    controls.maxPolarAngle = 1.62
    // The hand of the user always wins from a flight.
    controls.addEventListener('start', () => {
      this.flight = null
    })
    // The arrow keys move the picture when the canvas has the focus.
    canvas.tabIndex = 0
    controls.listenToKeyEvents(canvas)
    this.controls = controls
  }

  get view(): View {
    return {
      position: this.camera.position.toArray(),
      target: this.controls.target.toArray(),
    }
  }

  /** The part of the picture that the panels leave free, in CSS pixels. */
  get free(): { left: number; right: number; top: number; bottom: number } {
    const { insets, size } = this
    return {
      left: insets.left,
      right: size.width - insets.right,
      top: insets.top,
      bottom: size.height - insets.bottom,
    }
  }

  get isFlying(): boolean {
    return this.flight !== null
  }

  setSize(width: number, height: number): void {
    this.size = { width, height }
    this.camera.aspect = width / height
    // A tall window sees more, or a building would not fit in it from close by.
    this.camera.fov = width / height < 0.8 ? 38 : 30
    this.camera.updateProjectionMatrix()
  }

  /** Keeps room free for panels: the target is in the middle of what they leave. */
  setInsets(insets: Partial<Insets>): void {
    this.insets = { ...NO_INSETS, ...insets }
  }

  /** Goes to a view: smoothly, or at once if the user wants less motion or `seconds` is 0. */
  fly(to: View, seconds = FLIGHT_SECONDS): void {
    if (seconds > 0 && !this.lessMotion()) {
      this.flight = { from: this.view, to, seconds, done: 0 }
      return
    }
    this.flight = null
    if (seconds === 0) this.shownInsets = this.insets
    this.place(to)
  }

  /** Goes to where all of `box` is in the picture, seen from `direction`. */
  flyTo(
    box: Box3,
    direction: Point,
    { seconds = FLIGHT_SECONDS, beside = 0, closest = 0 }: Flight = {},
  ): void {
    const { insets, size } = this
    const center = box.getCenter(new Vector3())
    const room = { ...insets, left: insets.left + beside, right: insets.right + beside }
    const distance = Math.max(closest, distanceToFit(box, direction, this.camera.fov, size, room))
    const position = new Vector3(...direction).setLength(distance).add(center)
    this.fly({ position: position.toArray(), target: center.toArray() }, seconds)
  }

  /** Moves the camera on by one frame. */
  tick(seconds: number): void {
    const { camera, controls, flight, size } = this
    controls.enableDamping = !this.lessMotion()
    if (flight) {
      flight.done = Math.min(1, flight.done + seconds / flight.seconds)
      this.place(viewDuring(flight.from, flight.to, ease(flight.done)))
      if (flight.done === 1) this.flight = null
    } else {
      controls.update(seconds)
    }

    const share = this.lessMotion() ? 1 : 1 - Math.exp(-seconds * 5)
    const [shown, wanted] = [this.shownInsets, this.insets]
    this.shownInsets = {
      left: mix(shown.left, wanted.left, share),
      right: mix(shown.right, wanted.right, share),
      top: mix(shown.top, wanted.top, share),
      bottom: mix(shown.bottom, wanted.bottom, share),
    }
    const { left, right, top, bottom } = this.shownInsets
    const { width, height } = size
    camera.setViewOffset(width, height, (right - left) / 2, (bottom - top) / 2, width, height)
    // What is drawn over the picture is placed before the picture itself is drawn.
    camera.updateMatrixWorld()
  }

  dispose(): void {
    this.controls.dispose()
  }

  private place({ position, target }: View): void {
    this.camera.position.set(...position)
    this.controls.target.set(...target)
    this.camera.lookAt(this.controls.target)
  }
}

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

/** The user can go as far away as this, in metres, or a bit further than what a large building needs. */
const MOST_AWAY = 130
const FURTHER = 1.2
/** What is closer than this to the camera is not drawn, in metres. */
const NEAREST = 0.1
/** The same as a share of the way to the target, for a camera that is further away than usual. */
const NEAREST_SHARE = 0.004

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

/** A place on the way of a camera. */
export interface Waypoint {
  view: View
  /** The seconds until the next one. At the last one, the camera stays for that long. */
  seconds: number
}

/** How long a camera takes for the whole way, with the time that it stays at the end. */
export const secondsOf = (path: readonly Waypoint[]): number =>
  path.reduce((total, { seconds }) => total + seconds, 0)

/**
 * The view so many seconds after a camera has begun its way. It passes each waypoint at its time,
 * starts and ends gently, and never jerks in between. It also never swings out further than the
 * waypoints around it, so that a camera that just fits beside a wall does not go through it.
 */
export function viewAlong(path: readonly Waypoint[], seconds: number): View {
  const times = path.map((_, index) => secondsOf(path.slice(0, index)))
  // The last one of two at the same time counts: the camera cuts to it.
  const index = Math.max(
    times.findLastIndex((time) => time <= seconds),
    0,
  )
  const [from, to] = [path[index], path[index + 1]]
  if (!from) throw new Error('A camera needs a place to be')
  if (!to || seconds <= 0) return from.view
  const share = (seconds - (times[index] ?? 0)) / from.seconds
  const along = (what: keyof View): Point => {
    const axis = (at: 0 | 1 | 2): number => {
      const values = path.map(({ view }) => view[what][at])
      const slope = (place: number) => slopeAt(path, values, place) * from.seconds
      return between(values[index] ?? 0, values[index + 1] ?? 0, slope(index), slope(index + 1))
    }
    return [axis(0), axis(1), axis(2)]
  }
  /** The cubic curve with these ends, and with these slopes there. */
  const between = (a: number, b: number, slopeA: number, slopeB: number): number => {
    const [t, t2, t3] = [share, share ** 2, share ** 3]
    return (
      a * (2 * t3 - 3 * t2 + 1) +
      b * (3 * t2 - 2 * t3) +
      slopeA * (t3 - 2 * t2 + t) +
      slopeB * (t3 - t2)
    )
  }
  return { position: along('position'), target: along('target') }
}

/**
 * How fast a value changes at a waypoint, per second. Where it turns round it stands still, and
 * elsewhere it is a mean of the speeds before and after it (Fritsch and Butland, 1984).
 */
function slopeAt(path: readonly Waypoint[], values: readonly number[], index: number): number {
  const [before, after] = [path[index - 1]?.seconds ?? 0, path[index]?.seconds ?? 0]
  const [last, value, next] = [values[index - 1], values[index], values[index + 1]]
  if (last === undefined || value === undefined || next === undefined) return 0
  if (before <= 0 || after <= 0) return 0
  const [arriving, leaving] = [(value - last) / before, (next - value) / after]
  if (arriving * leaving <= 0) return 0
  const [a, b] = [2 * after + before, after + 2 * before]
  return (a + b) / (a / arriving + b / leaving)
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
  readonly camera = new PerspectiveCamera(30, 1, NEAREST, 900)
  private readonly controls: OrbitControls
  private flight: { from: View; to: View; seconds: number; done: number } | null = null
  private size = { width: 1, height: 1 }
  private insets = NO_INSETS
  /** Where the camera of the film view is. The user cannot move it. */
  private filmed: View | null = null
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
    controls.maxDistance = MOST_AWAY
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

  /** Has the target in the middle of the free part at once, without moving there. */
  settle(): void {
    this.shownInsets = this.insets
  }

  /** Goes to a view: smoothly, or at once if the user wants less motion or `seconds` is 0. */
  fly(to: View, seconds = FLIGHT_SECONDS): void {
    const away = new Vector3(...to.position).distanceTo(new Vector3(...to.target))
    this.controls.maxDistance = Math.max(this.controls.maxDistance, away * FURTHER)
    if (seconds > 0 && !this.lessMotion()) {
      this.flight = { from: this.view, to, seconds, done: 0 }
      return
    }
    this.flight = null
    if (seconds === 0) this.settle()
    this.place(to)
  }

  /**
   * Puts the camera where the film view wants it, frame by frame. With `null`, it stays there and is
   * in the hands of the user again.
   */
  film(view: View | null): void {
    this.filmed = view
    this.flight = null
    this.controls.enabled = view === null
  }

  /** Goes to where all of `box` is in the picture, seen from `direction`. */
  flyTo(
    box: Box3,
    direction: Point,
    { seconds = FLIGHT_SECONDS, beside = 0, closest = 0 }: Flight = {},
  ): void {
    this.fly(this.viewOf(box, direction, { beside, closest }), seconds)
  }

  /** From where all of `box` is in the picture, seen from `direction`. */
  viewOf(box: Box3, direction: Point, { beside = 0, closest = 0 }: Flight = {}): View {
    const { insets, size } = this
    const center = box.getCenter(new Vector3())
    const room = { ...insets, left: insets.left + beside, right: insets.right + beside }
    const distance = Math.max(closest, distanceToFit(box, direction, this.camera.fov, size, room))
    const position = new Vector3(...direction).setLength(distance).add(center)
    return { position: position.toArray(), target: center.toArray() }
  }

  /** Moves the camera on by one frame. */
  tick(seconds: number): void {
    const { camera, controls, flight, size } = this
    controls.enableDamping = !this.lessMotion()
    if (this.filmed) {
      this.place(this.filmed)
    } else if (flight) {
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
    // From far away, surfaces close to each other would flicker.
    const away = controls.getDistance()
    camera.near = away > MOST_AWAY ? away * NEAREST_SHARE : NEAREST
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

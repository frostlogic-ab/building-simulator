import { distance, type Point } from './polyline'

export interface CameraView {
  position: Point
  /** The point the camera looks at and focuses on. */
  target: Point
}

export interface CameraPath {
  seconds: number
  /** Whether the path ends where it starts. */
  closed: boolean
  views: readonly CameraView[]
}

/** One round through the plant room: 60 seconds, always the same. */
export const BENCHMARK_PATH: CameraPath = {
  seconds: 60,
  closed: true,
  views: [
    { position: [-5.4, 1.55, 3.4], target: [-5, 1.25, -3.3] },
    { position: [-5.2, 1.25, 0.1], target: [-5.3, 1, -3.3] },
    { position: [-2.6, 1.5, 0.3], target: [-1.5, 1.3, -3.4] },
    { position: [0.3, 1.7, 0.8], target: [2.4, 1.5, -4.1] },
    { position: [3.1, 1.25, 0.1], target: [5.5, 0.95, -2.5] },
    { position: [4.4, 1.9, 2.6], target: [7.1, 1.5, -1] },
    { position: [1.8, 2.5, 4.1], target: [1, 1.7, -3] },
    { position: [-2.6, 2.3, 4.2], target: [-1.2, 1.7, -3] },
  ],
}

/** The shot in the exported video: past the heat exchanger, then out over the whole room. */
export const FILM_PATH: CameraPath = {
  seconds: 10,
  closed: false,
  views: [
    { position: [-6.3, 1.15, -0.9], target: [-6.1, 1, -3.2] },
    { position: [-4.9, 1.2, -0.2], target: [-5, 1.05, -3.2] },
    { position: [-3, 1.5, 1.6], target: [-2.4, 1.4, -3.3] },
    { position: [-0.8, 1.9, 4], target: [0.9, 1.6, -3.2] },
  ],
}

const catmullRom = (a: number, b: number, c: number, d: number, t: number): number =>
  0.5 *
  (2 * b + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t * t + (3 * b - a - 3 * c + d) * t * t * t)

/** Where the camera is after `seconds`. Depends on nothing else, so every run is the same. */
export function viewAt(path: CameraPath, seconds: number): CameraView {
  const { views, closed } = path
  const spans = closed ? views.length : views.length - 1
  const progress = Math.min(Math.max(seconds / path.seconds, 0), 1)
  // An open path starts and stops gently. A closed one keeps its speed.
  const eased = closed ? progress : progress * progress * (3 - 2 * progress)
  const along = eased * spans
  const span = Math.min(Math.floor(along), spans - 1)
  const view = (i: number): CameraView => {
    const index = closed
      ? (i + views.length) % views.length
      : Math.min(Math.max(i, 0), views.length - 1)
    const found = views[index]
    if (!found) throw new Error('A camera path needs at least one view')
    return found
  }
  const [a, b, c, d] = [view(span - 1), view(span), view(span + 1), view(span + 2)]
  const blend = (part: keyof CameraView): Point => {
    const axis = (i: 0 | 1 | 2) =>
      catmullRom(a[part][i], b[part][i], c[part][i], d[part][i], along - span)
    return [axis(0), axis(1), axis(2)]
  }
  return { position: blend('position'), target: blend('target') }
}

export const focusDistance = (view: CameraView): number => distance(view.position, view.target)

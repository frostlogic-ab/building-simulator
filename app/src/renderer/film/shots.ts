import type {
  CameraPoint,
  Film,
  PointInfo,
  Position,
  Shot,
  ShotAction,
  ShotView,
  Value,
} from '../../shared/api'
import { secondsOf, type View as CameraView, type Waypoint } from '../scene/camera'
import type { Point } from '../scene/geometry'
import type { Building } from '../state/building'
import type { Store } from '../state/store'
import { systemsOf } from '../ui/systems'
import type { Selection, View } from '../ui/view'

/** The shortest and the longest shot that the building file allows, in seconds. */
export const SHORTEST = 0.5
export const LONGEST = 600

/** A new camera point is this many seconds after the one before it. */
export const USUAL_SECONDS = 4

const centimetres = (metres: number) => Math.round(metres * 100) / 100 + 0

/** From the 3D view, where y is up and z to the south, to the building file. */
export const toBuilding = ([x, y, z]: Point): Position => ({
  x_m: centimetres(x),
  y_m: centimetres(-z),
  z_m: centimetres(y),
})

const toScene = ({ x_m: x, y_m: y, z_m: z }: Position): Point => [x, z, -y]

export const cameraViewOf = ({ position, target }: CameraPoint): CameraView => ({
  position: toScene(position),
  target: toScene(target),
})

export const cameraPointOf = ({ position, target }: CameraView, seconds: number): CameraPoint => ({
  position: toBuilding(position),
  target: toBuilding(target),
  duration_s: seconds,
})

/** The way of the camera in a shot. */
export const pathOf = ({ camera }: Pick<Shot, 'camera'>): Waypoint[] =>
  camera.map((point) => ({ view: cameraViewOf(point), seconds: point.duration_s }))

/** How long a shot takes, in seconds. */
export const lengthOf = (shot: Pick<Shot, 'camera'>): number => secondsOf(pathOf(shot))

/** One slow shot round the building, for one that has none of its own. */
export function shotAround(views: readonly CameraView[]): Shot {
  const camera = views.map((view, index) =>
    cameraPointOf(view, index < views.length - 1 ? USUAL_SECONDS * 2 : 0),
  )
  return { name: 'Around the building', speed: 1, camera }
}

/**
 * The shots to play, and whether they can be changed. A recording is filmed with the shots that its
 * building has now. When another building runs, only those in the recording are known.
 */
export function shotsIn({ building, live }: Pick<Store, 'building' | 'live'>): {
  film: Film
  canChange: boolean
} {
  const isSame = live !== undefined && live.model.name === building?.model.name
  return { film: (isSame ? live : building)?.model.film ?? { shots: [] }, canChange: isSame }
}

/** Shows the building as a shot wants it. What is not in the building any more is left out. */
export function showIn(view: View, wanted: ShotView | undefined, building: Building): void {
  const { system, inside, top_floor: topFloor, front_closed: isFrontClosed } = wanted ?? {}
  view.screen = 'building'
  // It also lets go of what was selected.
  view.system = systemsOf(building).find(({ id }) => id === system)?.id ?? 'all'
  view.topFloor = topFloor ?? null
  view.isFrontClosed = isFrontClosed ?? false
  const selected = inside === undefined ? null : placeOf(inside, building)
  if (selected) view.selected = selected
}

function placeOf(id: string, { model }: Building): Selection | null {
  if (model.equipment.some((it) => it.id === id)) return { kind: 'equipment', id }
  return model.rooms.some((it) => it.id === id) ? { kind: 'room', id } : null
}

/** What a person can do to a point in a shot. `undefined` when it can only be read. */
export function actionOn({ id, kind, writable }: PointInfo, value: Value): ShotAction | undefined {
  if (kind === 'physical') return { type: 'change-physically', point: id, value }
  if (kind === 'actuator') return { type: 'set-hand', point: id, value }
  return writable ? { type: 'write', point: id, value } : undefined
}

/** `list` with the item at `index` one place further on, or back with -1. */
export function moved<Item>(list: readonly Item[], index: number, by: 1 | -1): Item[] {
  const items = [...list]
  const [item] = items.splice(index, 1)
  if (item !== undefined) items.splice(Math.min(Math.max(index + by, 0), items.length), 0, item)
  return items
}

/**
 * The camera points with times that the building file allows. A shot that would take no time stays
 * at its last point, and one that would take too long gets shorter where it is longest.
 */
export function withUsableTimes(camera: readonly CameraPoint[]): CameraPoint[] {
  const total = lengthOf({ camera: [...camera] })
  const times = camera.map((point) => point.duration_s)
  if (total < SHORTEST) times[times.length - 1] = USUAL_SECONDS
  for (let excess = total - LONGEST; excess > 0;) {
    const longest = Math.max(...times)
    const less = Math.min(longest, excess)
    times[times.indexOf(longest)] = longest - less
    excess -= less
  }
  return camera.map((point, index) => ({ ...point, duration_s: times[index] ?? 0 }))
}

/** The camera points with a new one at the end, to which the camera then moves. */
export function withPoint(camera: readonly CameraPoint[], view: CameraView): CameraPoint[] {
  const before = camera.map((point, index) =>
    index === camera.length - 1 && point.duration_s === 0
      ? { ...point, duration_s: USUAL_SECONDS }
      : point,
  )
  // One alone is a shot that stands still, so it needs a length of its own.
  return [...before, cameraPointOf(view, camera.length === 0 ? USUAL_SECONDS : 0)]
}

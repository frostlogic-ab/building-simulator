import type { Model, PointId, PointValues } from '../../../shared/api'
import type { Building } from '../../state/building'
import { History, type Sample } from '../../state/history'
import { cabinetTrend } from './cabinets'
import { mainPoint } from './equipment'
import { type Point, pointsOf, setpointsBySensor } from './points'
import { waterCounterOf } from './water-use'
import { decimalsOf, words } from './words'

/** One line of a chart: one version of the value of a point. */
export interface Line {
  readonly name: 'Commanded' | 'True' | 'Measured' | 'Goods' | 'Air'
  readonly point: PointId
  readonly version: keyof Omit<PointValues, 'decider'>
}

/** What the chart of a piece of equipment or a room shows. The first line is the main one. */
export interface Trend {
  readonly title: string
  readonly unit: string
  readonly decimals: number
  readonly lines: readonly Line[]
}

/** The chart of the number that says most about a piece of equipment. Some have none. */
export function trendOf(building: Building, equipment: string): Trend | undefined {
  const cold = cabinetTrend(building, equipment)
  if (cold) return cold
  const points = pointsOf(building, equipment)
  const main = mainPoint(points)
  return main && trendOfPoint(main, points)
}

/** The chart of the air in a room, from the first device there that measures it. */
export function roomTrend(building: Building, room: string): Trend | undefined {
  for (const { id, room: place } of building.model.equipment) {
    if (place !== room) continue
    const points = pointsOf(building, id)
    const sensor = points.find(({ name }) => name === 'room-temperature')
    if (sensor) return { ...trendOfPoint(sensor, points), title: 'Temperature' }
  }
  return undefined
}

function trendOfPoint(point: Point, points: readonly Point[]): Trend {
  const { id, kind, name, range } = point
  const setpoint = setpointsBySensor(points).get(id)
  const lines: Line[] = []
  if (kind === 'status') lines.push({ name: 'Measured', point: id, version: 'measured' })
  else if (kind !== 'setpoint') lines.push({ name: 'True', point: id, version: 'true_value' })
  if (setpoint) lines.push({ name: 'Commanded', point: setpoint.id, version: 'commanded' })
  else if (kind === 'actuator' || kind === 'setpoint') {
    lines.push({ name: 'Commanded', point: id, version: 'commanded' })
  }
  return { title: words(name), unit: range?.unit ?? '', decimals: decimalsOf(range), lines }
}

/**
 * Remembers what the charts show over the last 24 hours, for everything in the building. A chart
 * then has its past from the moment it is opened.
 */
export class Trends {
  #histories = new Map<string, History>()
  #newest = new Map<string, Sample>()
  /** The past of the building that runs, while a recording is shown. */
  #live: { histories: Map<string, History>; newest: Map<string, Sample> } | undefined
  #past = 0
  #lines: readonly Line[] = []
  #model: Model | undefined

  /**
   * Takes in the newest values. `past` is another number when what came before is not their past, as
   * `past` of the store says.
   */
  add(building: Building, past = 0): void {
    if (past !== this.#past) this.#leave(past)
    if (building.model !== this.#model) this.#follow(building)
    for (const line of this.#lines) {
      const value = building.points.get(line.point)?.[line.version]
      if (typeof value !== 'number') continue
      const key = keyOf(line)
      let history = this.#histories.get(key)
      if (!history) this.#histories.set(key, (history = new History()))
      history.add(building.seconds, value)
      this.#newest.set(key, { seconds: building.seconds, value })
    }
  }

  /** The past of a line, the oldest first. It ends at the value now, as the numbers beside it do. */
  samplesOf(line: Line): readonly Sample[] {
    const samples = this.#histories.get(keyOf(line))?.samples ?? []
    const newest = this.#newest.get(keyOf(line))
    const isNewer = newest && newest.seconds > (samples.at(-1)?.seconds ?? -Infinity)
    return isNewer ? [...samples, newest] : samples
  }

  #leave(past: number): void {
    if (this.#past === 0) this.#live = { histories: this.#histories, newest: this.#newest }
    const known = past === 0 ? this.#live : undefined
    this.#histories = known?.histories ?? new Map<string, History>()
    this.#newest = known?.newest ?? new Map<string, Sample>()
    this.#past = past
  }

  #follow(building: Building): void {
    const { equipment, rooms } = (this.#model = building.model)
    const trends = [
      ...equipment.map(({ id }) => trendOf(building, id)),
      ...rooms.map(({ id }) => roomTrend(building, id)),
    ]
    const lines = [
      ...trends.flatMap((trend) => trend?.lines ?? []),
      ...equipment.flatMap(({ id }) => waterCounterOf(building, id) ?? []),
    ]
    const byKey = new Map(lines.map((line) => [keyOf(line), line]))
    this.#lines = [...byKey.values()]
    for (const key of this.#histories.keys()) {
      if (byKey.has(key)) continue
      this.#histories.delete(key)
      this.#newest.delete(key)
    }
  }
}

const keyOf = ({ point, version }: Line) => `${point} ${version}`

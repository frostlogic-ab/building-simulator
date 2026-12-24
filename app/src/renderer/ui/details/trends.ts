import type { Model, PointId, PointValues } from '../../../shared/api'
import type { Building } from '../../state/building'
import { History } from '../../state/history'
import { mainPoint } from './equipment'
import { type Point, pointsOf, setpointsBySensor } from './points'
import { decimalsOf, words } from './words'

/** One line of a chart: one version of the value of a point. */
export interface Line {
  readonly name: 'Commanded' | 'True' | 'Measured'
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
  readonly #histories = new Map<string, History>()
  #lines: readonly Line[] = []
  #model: Model | undefined

  /** Takes in the newest values. Gives whether there is something new to draw. */
  add(building: Building): boolean {
    if (building.model !== this.#model) this.#follow(building)
    let isNew = false
    for (const line of this.#lines) {
      const value = building.points.get(line.point)?.[line.version]
      if (typeof value !== 'number') continue
      isNew = this.historyOf(line).add(building.seconds, value) || isNew
    }
    return isNew
  }

  historyOf({ point, version }: Line): History {
    const key = `${point} ${version}`
    let history = this.#histories.get(key)
    if (!history) this.#histories.set(key, (history = new History()))
    return history
  }

  #follow(building: Building): void {
    const { equipment, rooms } = (this.#model = building.model)
    const trends = [
      ...equipment.map(({ id }) => trendOf(building, id)),
      ...rooms.map(({ id }) => roomTrend(building, id)),
    ]
    const lines = trends.flatMap((trend) => trend?.lines ?? [])
    const byKey = new Map(lines.map((line) => [`${line.point} ${line.version}`, line]))
    this.#lines = [...byKey.values()]
    for (const key of this.#histories.keys()) if (!byKey.has(key)) this.#histories.delete(key)
  }
}

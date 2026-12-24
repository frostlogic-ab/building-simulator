import type { Decider, PointId } from '../../../shared/api'
import type { Building } from '../../state/building'
import { type Point, pointsOf, reported, setpointsBySensor } from './points'
import { NOT_CONNECTED, type Status, statusOf } from './status'
import { codeOf, formatValue, words } from './words'

/** One line of the table with what is asked for, what is true and what is measured. */
export interface Row {
  readonly id: PointId
  readonly name: string
  readonly commanded: string
  readonly true: string
  readonly measured: string
  /** Who decides, when it is not the controller or the network. */
  readonly decider: string
}

/** A value that has only one version, such as an alarm. */
export interface Fact {
  readonly id: PointId
  readonly name: string
  readonly value: string
}

export interface EquipmentInWords {
  readonly code: string
  readonly name: string
  readonly place: string
  readonly status: Status
  readonly rows: readonly Row[]
  readonly facts: readonly Fact[]
}

const DECIDERS: Record<Decider, string> = { auto: '', hand: 'By hand', protection: 'Protection' }

/** Built from the point list alone, so that a new type of equipment needs nothing here. */
export function equipmentInWords(
  building: Building,
  equipment: string,
): EquipmentInWords | undefined {
  const { model } = building
  const found = model.equipment.find(({ id }) => id === equipment)
  if (!found) return undefined
  const points = pointsOf(building, equipment)
  return {
    code: codeOf(equipment),
    name: found.name,
    place: model.rooms.find(({ id }) => id === found.room)?.name ?? 'Plant space',
    status: statusOf(building, equipment),
    rows: rowsOf(points),
    facts: points.filter(isFact).map((point) => ({
      id: point.id,
      name: words(point.name),
      value: factValue(point),
    })),
  }
}

const isFact = ({ kind, range }: Point): boolean =>
  !range || kind === 'status' || kind === 'physical'

const factValue = (point: Point): string =>
  formatValue(reported(point), point.range, point.kind === 'setpoint' ? undefined : ['No', 'Yes'])

/** What is asked for comes first, and then what is only measured. */
function rowsOf(points: readonly Point[]): Row[] {
  const setpoints = setpointsBySensor(points)
  const paired = new Set([...setpoints.values()].map(({ id }) => id))
  const rows = points
    .filter((point) => !isFact(point) && !paired.has(point.id))
    .map((point) => {
      const { id, kind, name, range, values } = point
      const commanded = setpoints.get(id)?.values.commanded ?? values.commanded
      const order = kind === 'setpoint' ? 1 : kind === 'actuator' || setpoints.has(id) ? 0 : 2
      const row: Row = {
        id,
        name: words(name),
        commanded: formatValue(commanded, range),
        true: formatValue(values.true_value, range),
        measured: formatValue(values.measured, range),
        decider: DECIDERS[values.decider ?? 'auto'],
      }
      return { order, row }
    })
  return rows.sort((a, b) => a.order - b.order).map(({ row }) => row)
}

/** The value that says most about a piece of equipment, for a list. */
export function headline(building: Building, equipment: string): string {
  const status = statusOf(building, equipment)
  if (status === NOT_CONNECTED) return status.text
  const points = pointsOf(building, equipment)
  const point = mainPoint(points)
  if (point) return formatValue(reported(point), point.range)
  return points.some(({ kind }) => kind === 'physical') ? status.text : ''
}

/**
 * The number that says most: what the equipment holds at a setpoint, or else the first that it
 * measures, moves or reports.
 */
export function mainPoint(points: readonly Point[]): Point | undefined {
  const setpoints = setpointsBySensor(points)
  const numbers = points.filter(({ range }) => range)
  return (
    numbers.find(({ id }) => setpoints.has(id)) ??
    numbers.find(({ kind }) => kind === 'sensor') ??
    numbers.find(({ kind }) => kind === 'actuator') ??
    numbers[0]
  )
}

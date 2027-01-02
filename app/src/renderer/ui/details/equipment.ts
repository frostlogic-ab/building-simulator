import type { Decider, PointId } from '../../../shared/api'
import { coolingPower } from '../../equipment/cooling'
import { isLighting, isSockets, powerInto } from '../../equipment/electricity'
import { typeOf } from '../../equipment/type'
import type { Building } from '../../state/building'
import type { Sample } from '../../state/history'
import { formatNumber, formatPower } from '../format'
import { cabinetFacts } from './cabinets'
import { type Point, pointsOf, reported, setpointsBySensor } from './points'
import { refrigerationFacts } from './refrigeration'
import { NO_POWER, NOT_CONNECTED, type Status, statusOf } from './status'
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
  readonly id: string
  readonly name: string
  readonly value: string
}

export interface EquipmentInWords {
  readonly code: string
  readonly name: string
  readonly place: string
  readonly status: Status
  /** What says most about it, where no point has that alone. It comes before its points. */
  readonly keys: readonly Fact[]
  readonly rows: readonly Row[]
  /** So many of the rows and of the facts come before what can be changed. */
  readonly main?: { readonly rows: number; readonly facts: number }
  readonly facts: readonly Fact[]
}

const DECIDERS: Record<Decider, string> = { auto: '', hand: 'By hand', protection: 'Protection' }

/**
 * Built from the point list alone, so that a new type of equipment needs nothing here. Only what keeps goods
 * cold has more to say: `goods` is how warm they were lately, which tells how long they last.
 */
export function equipmentInWords(
  building: Building,
  equipment: string,
  goods: readonly Sample[] = [],
): EquipmentInWords | undefined {
  const { model } = building
  const found = model.equipment.find(({ id }) => id === equipment)
  if (!found) return undefined
  const points = pointsOf(building, equipment)
  const cold = cabinetFacts(building, equipment, goods)
  const told = new Set(cold?.map(({ id }) => id))
  const rows = rowsOf(points).filter(({ id }) => !told.has(id))
  return {
    code: codeOf(equipment),
    name: found.name,
    place: model.rooms.find(({ id }) => id === found.room)?.name ?? 'Plant space',
    status: statusOf(building, equipment),
    keys: cold ? [] : refrigerationFacts(building, equipment),
    rows: cold ? valveSecond(rows) : rows,
    ...(cold && { main: { rows: 2, facts: cold.length } }),
    facts: [
      ...(cold ?? []),
      ...electricFacts(building, equipment),
      ...(cold ? [] : coolingFacts(building, equipment)),
      ...points.filter(isFact).map((point) => ({
        id: point.id,
        name: words(point.name),
        value: factValue(point),
      })),
    ],
  }
}

/** The voltage and the current of what has a meter but does not report them, and the power of lamps. */
function electricFacts(building: Building, equipment: string): Fact[] {
  const { model, electricity } = building
  const type = typeOf(model, equipment)
  if (!type || electricity.size === 0) return []
  if (isLighting(type) || isSockets(type)) {
    return [{ id: 'power', name: 'Power', value: formatPower(powerInto(building, equipment)) }]
  }
  const meter = type.body.find((part) => part.type === 'electricity-meter')
  const flow = meter && electricity.get(`${equipment}/${meter.id}`)
  if (!flow) return []
  const reports = (quantity: string) =>
    type.sensors.some(({ measures }) => typeof measures === 'object' && quantity in measures)
  const phases = (values: readonly number[], decimals: number, unit: string) =>
    `${values.map((it) => formatNumber(it, decimals)).join(' / ')} ${unit}`
  return [
    ...(reports('voltage')
      ? []
      : [{ id: 'voltage', name: 'Voltage L1 / L2 / L3', value: phases(flow.voltages, 0, 'V') }]),
    ...(reports('current')
      ? []
      : [{ id: 'current', name: 'Current L1 / L2 / L3', value: phases(flow.currents, 1, 'A') }]),
  ]
}

/** What evaporators do that no sensor tells: the heat that they take up, and the frost on them. */
function coolingFacts(building: Building, equipment: string): Fact[] {
  const cooling = coolingPower(building, equipment)
  if (cooling === undefined) return []
  const power = building.points.get(`${equipment}/power`)?.true_value
  const frost = Object.entries(building.frost ?? {}).filter(([id]) =>
    id.startsWith(`${equipment}/`),
  )
  const mass = frost.reduce((sum, [, it]) => sum + it.mass, 0)
  return [
    { id: 'cooling', name: 'Cooling', value: formatPower(Math.max(0, cooling)) },
    // Right after a start or a stop, the two do not belong together.
    ...(typeof power === 'number' && power > LEAST_POWER && cooling > 0
      ? [
          {
            id: 'cooling-per-kw',
            name: 'Cooling for each kW',
            value: formatNumber(cooling / power, 1),
          },
        ]
      : []),
    ...(frost.length > 0
      ? [{ id: 'frost', name: 'Frost', value: `${formatNumber(mass, 2)} kg` }]
      : []),
  ]
}

/** With less than so many kW, a compressor stands still. */
const LEAST_POWER = 0.1

const isFact = ({ kind, range }: Point): boolean =>
  !range || kind === 'status' || kind === 'physical'

const factValue = (point: Point): string =>
  formatValue(reported(point), point.range, point.kind === 'setpoint' ? undefined : ['No', 'Yes'])

/** In a cabinet, the valve is what holds the air at its setpoint. */
const valveSecond = (rows: readonly Row[]): Row[] => {
  const isValve = ({ id }: Row) => id.endsWith('/expansion-valve')
  const [first, ...others] = rows.filter((row) => !isValve(row))
  return first ? [first, ...rows.filter(isValve), ...others] : [...rows]
}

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
  // The three phases of one quantity go together.
  const quantity = (id: string) => id.replace(/-l[123]$/, '')
  const first = (id: string) => rows.findIndex(({ row }) => quantity(row.id) === quantity(id))
  const places = new Map(rows.map(({ row }) => [row.id, first(row.id)]))
  const place = ({ row }: { row: Row }) => places.get(row.id) ?? 0
  return rows.sort((a, b) => a.order - b.order || place(a) - place(b)).map(({ row }) => row)
}

/** The value that says most about a piece of equipment, for a list. */
export function headline(building: Building, equipment: string): string {
  const status = statusOf(building, equipment)
  if (status === NOT_CONNECTED) return status.text
  if (status.text === NO_POWER.text) return status.text
  const type = typeOf(building.model, equipment)
  if ((isLighting(type) || isSockets(type)) && building.electricity.size > 0) {
    return formatPower(powerInto(building, equipment))
  }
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
    // A meter measures the current in each phase too, but the power says it all.
    numbers.find(({ kind, name }) => kind === 'sensor' && name === 'power') ??
    numbers.find(({ kind }) => kind === 'sensor') ??
    numbers.find(({ kind }) => kind === 'actuator') ??
    numbers[0]
  )
}

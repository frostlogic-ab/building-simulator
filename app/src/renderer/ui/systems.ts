import type { Building } from '../state/building'
import { formatNumber, formatTemperature } from './format'

export type SystemId = 'all' | 'air' | 'heat' | 'el' | 'net' | 'temp' | 'none'

export interface System {
  readonly id: SystemId
  readonly name: string
  /** One live value. Empty for the two choices that are not a system. */
  readonly value: string
}

/**
 * The systems to choose from, with what each one does now. The points of the building decide which
 * ones it has, so there is nothing here about any one building or type of equipment.
 */
export function systemsOf(building: Building): System[] {
  const flows = trueNumbers(building, 'air-flow')
  const valves = trueNumbers(building, 'heating-valve')
  const power = trueNumbers(building, 'power')
  const devices = networkDevices(building)
  const temperature = roomTemperature(building)

  const systems: System[] = [{ id: 'all', name: 'Everything', value: '' }]
  if (flows.length > 0) {
    systems.push({ id: 'air', name: 'Ventilation', value: `${formatNumber(sum(flows))} l/s` })
  }
  if (valves.length > 0) {
    const open = formatNumber(sum(valves) / valves.length)
    systems.push({ id: 'heat', name: 'Heating', value: `valve ${open} %` })
  }
  if (power.length > 0) {
    const unit = unitOf(building, 'power')
    systems.push({ id: 'el', name: 'Electricity', value: `${formatNumber(sum(power), 1)} ${unit}` })
  }
  if (devices > 0) {
    const value = devices === 1 ? '1 device' : `${String(devices)} devices`
    systems.push({ id: 'net', name: 'Network', value })
  }
  if (temperature !== undefined) {
    systems.push({ id: 'temp', name: 'Room temperatures', value: formatTemperature(temperature) })
  }
  systems.push({ id: 'none', name: 'Building only', value: '' })
  return systems
}

/** The true air temperature of the rooms, where a large room counts for more than a small one. */
export function roomTemperature({ model, points }: Building): number | undefined {
  const rooms = new Map(model.rooms.map((room) => [room.id, room]))
  let areas = 0
  let total = 0
  for (const { id, room: roomId } of model.equipment) {
    const temperature = points.get(`${id}/room-temperature`)?.true_value
    const room = roomId === undefined ? undefined : rooms.get(roomId)
    if (typeof temperature !== 'number' || !room) continue
    // Two sensors in one room measure the same air.
    rooms.delete(room.id)
    const area = room.size.width_m * room.size.depth_m
    areas += area
    total += area * temperature
  }
  return areas > 0 ? total / areas : undefined
}

/** The true value of each point with this name, whatever equipment it belongs to. */
function trueNumbers({ points }: Building, name: string): number[] {
  return [...points].flatMap(([id, { true_value: value }]) =>
    id.endsWith(`/${name}`) && typeof value === 'number' ? [value] : [],
  )
}

const unitOf = ({ model }: Building, name: string): string =>
  model.points.find(({ id }) => id.endsWith(`/${name}`))?.range?.unit ?? ''

/** A device has something to say on the network. A part that only a hand can change has not. */
function networkDevices({ model }: Building): number {
  const talking = model.points.filter(({ kind }) => kind !== 'physical')
  const owners = new Set(talking.map(({ id }) => id.slice(0, id.indexOf('/'))))
  return model.equipment.filter(({ id }) => owners.has(id)).length
}

const sum = (values: number[]): number => values.reduce((total, value) => total + value, 0)

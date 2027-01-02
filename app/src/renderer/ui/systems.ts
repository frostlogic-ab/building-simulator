import type { Medium, PointInfo } from '../../shared/api'
import { coolingNow, coolingOf } from '../equipment/cooling'
import { powerIntoBuilding } from '../equipment/electricity'
import { litresIn, tapWaterOf } from '../equipment/tap-water'
import type { Building } from '../state/building'
import { formatNumber, formatTemperature } from './format'

/** The end of a duct that is outside, in the building file. */
const OUTDOORS = 'outdoor'

export type SystemId = 'all' | 'air' | 'heat' | 'cool' | 'el' | 'water' | 'net' | 'temp' | 'none'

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
  const flows = airFromOutdoors(building)
  const valves = trueNumbers(building, 'heating-valve')
  const meters = trueNumbers(building, 'power')
  // What each device reports is not all of it: lamps and sockets have no meter.
  const power = powerIntoBuilding(building) ?? (meters.length > 0 ? sum(meters) : undefined)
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
  const cooling = coolingNow(building)
  if (cooling !== undefined) {
    // Less than nothing is what little heat leaks out of a machine that stands still.
    const value = `${formatNumber(Math.max(0, cooling), 1)} kW`
    systems.push({
      id: 'cool',
      name: isOnlyRefrigeration(building) ? 'Refrigeration' : 'Cooling',
      value,
    })
  }
  if (power !== undefined) {
    systems.push({ id: 'el', name: 'Electricity', value: `${formatNumber(power, 1)} kW` })
  }
  const { fromStreet } = tapWaterOf(building.model)
  if (fromStreet.length > 0) {
    const litres = litresIn(building.flows, fromStreet) * 60
    systems.push({ id: 'water', name: 'Water', value: `${formatNumber(litres, 1)} l/min` })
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

/** Whether the cooling is all for food, with refrigerant, as in a store. No cold water cools a room then. */
function isOnlyRefrigeration({ model }: Pick<Building, 'model'>): boolean {
  const { connections } = coolingOf(model)
  const media = model.connections.filter(({ id }) => connections.has(id)).map((it) => it.medium)
  return media.includes('refrigerant') && !media.includes('water')
}

/** The equipment that belongs to a system, by id. The two choices that are not one have none. */
export function equipmentIn({ model }: Pick<Building, 'model'>, system: SystemId): string[] {
  const { equipment, connections, points } = model
  const tapWater = tapWaterOf(model)
  const cooling = coolingOf(model)
  const joinedBy = (medium: Medium) =>
    new Set(
      connections
        .filter((it) => it.medium === medium)
        .filter(({ id }) => !tapWater.connections.has(id) && !cooling.connections.has(id))
        .flatMap(({ from, to }) => [from.id, to.id]),
    )
  const withPoint = (matches: (point: PointInfo) => boolean) =>
    new Set(points.filter(matches).map(({ id }) => id.slice(0, id.indexOf('/'))))
  const members = {
    all: () => new Set<string>(),
    none: () => new Set<string>(),
    temp: () => new Set<string>(),
    air: () => joinedBy('air'),
    heat: () => joinedBy('water'),
    cool: () => cooling.equipment,
    water: () => tapWater.equipment,
    el: () =>
      new Set([...joinedBy('electricity'), ...withPoint(({ id }) => id.endsWith('/power'))]),
    net: () => withPoint(({ kind }) => kind !== 'physical'),
  }[system]()
  return equipment.map(({ id }) => id).filter((id) => members.has(id))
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

/** What each unit that is joined to the outdoors moves. The dampers behind it pass the same air on. */
function airFromOutdoors({ model, points }: Building): number[] {
  const units = new Set(
    model.connections
      .filter(({ medium, from, to }) => medium === 'air' && [from.id, to.id].includes(OUTDOORS))
      .flatMap(({ from, to }) => [from.id, to.id]),
  )
  return [...units].flatMap((id) => {
    const value = points.get(`${id}/air-flow`)?.true_value
    return typeof value === 'number' ? [value] : []
  })
}

/** A device has something to say on the network. A part that only a hand can change has not. */
function networkDevices({ model }: Building): number {
  return equipmentIn({ model }, 'net').length
}

const sum = (values: number[]): number => values.reduce((total, value) => total + value, 0)

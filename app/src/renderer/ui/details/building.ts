import type { ActivityEntry, Range, Value } from '../../../shared/api'
import { outdoorTemperature, roomTemperature as temperatureIn } from '../../building/conditions'
import type { Building } from '../../state/building'
import { roomTemperature } from '../systems'
import { headline } from './equipment'
import { type Point, pointsOf, reported, setpointsBySensor } from './points'
import { codeOf, formatValue, nameIn, words } from './words'

const CELSIUS: Range = { unit: '°C', min: -50, max: 50 }

/** A name with its value. */
export interface Named {
  readonly name: string
  readonly value: string
}

export interface RoomInWords {
  readonly name: string
  readonly area: string
  /** The true temperature of the air. */
  readonly temperature: string
  readonly values: readonly Named[]
  readonly equipment: readonly { id: string; name: string; code: string; value: string }[]
}

export function roomInWords(building: Building, room: string): RoomInWords | undefined {
  const { model } = building
  const found = model.rooms.find(({ id }) => id === room)
  if (!found) return undefined
  const equipment = model.equipment.filter((it) => it.room === room)
  const { width_m: width, depth_m: depth, height_m: height } = found.size
  return {
    name: found.name,
    area: `${(width * depth).toFixed(0)} m²`,
    temperature: formatValue(temperatureIn(building, room), CELSIUS),
    values: [
      ...airValues(equipment.map(({ id }) => pointsOf(building, id))),
      { name: 'Ceiling height', value: `${height.toFixed(1)} m` },
    ],
    equipment: equipment.map(({ id, name }) => ({
      id,
      name,
      code: codeOf(id),
      value: headline(building, id),
    })),
  }
}

/** What the first device that measures the air says of it, and what it is asked to hold. */
function airValues(devices: readonly Point[][]): Named[] {
  for (const points of devices) {
    const sensor = points.find(({ name }) => name === 'room-temperature')
    if (!sensor) continue
    const setpoint = setpointsBySensor(points).get(sensor.id)
    return [
      { name: 'Measured', value: formatValue(reported(sensor), sensor.range) },
      ...(setpoint
        ? [{ name: 'Setpoint', value: formatValue(setpoint.values.commanded, setpoint.range) }]
        : []),
    ]
  }
  return []
}

export interface BuildingInWords {
  readonly description: string
  readonly rooms: string
  readonly outdoors: string
}

export function buildingInWords(building: Building): BuildingInWords {
  return {
    description: building.model.description ?? building.model.name,
    rooms: formatValue(roomTemperature(building), CELSIUS),
    outdoors: formatValue(outdoorTemperature(building), CELSIUS),
  }
}

/** One change in the activity list. */
export interface Change {
  /** Hours and minutes. */
  readonly time: string
  readonly who: string
  readonly what: string
  /** The old and the new value, and how it was changed if that was not a plain write. */
  readonly change: string
}

const HOW: Partial<Record<ActivityEntry['change'], string>> = {
  hand: 'in Hand',
  auto: 'back in Auto',
  protection: 'by its protection',
  'protection-ended': 'its protection has ended',
}

/** The last changes, the newest first. */
export function lastChanges({ activity, model }: Building, count: number): Change[] {
  return activity
    .slice(-count)
    .reverse()
    .map((entry) => {
      const { time, who, undo } = entry
      const { what, change } = inWords(entry)
      return { time: time.slice(11, 16), who, what, change: undo ? `${change}, undo` : change }
    })

  function inWords(entry: ActivityEntry): Pick<Change, 'what' | 'change'> {
    switch (entry.change) {
      case 'added':
      case 'removed':
        return { what: codeOf(entry.equipment), change: words(entry.change) }
      case 'connected':
      case 'disconnected':
        return { what: words(entry.connection), change: words(entry.change) }
      case 'size':
      case 'setting': {
        const id = entry.change === 'size' ? entry.size : entry.setting
        const found = model.equipment.find((it) => it.id === entry.equipment)
        const unit = (found?.sizes?.[id] ?? found?.settings?.[id])?.unit
        const show = (value: Value) =>
          typeof value === 'number'
            ? `${String(value)} ${unit ?? ''}`.trimEnd()
            : formatValue(value, undefined)
        return {
          what: nameOf(entry.equipment, id),
          change: `${show(entry.old)} → ${show(entry.new)}`,
        }
      }
      default: {
        const { point, old, new: now } = entry
        const range = model.points.find(({ id }) => id === point)?.range
        const values = `${formatValue(old, range)} → ${formatValue(now, range)}`
        const change = [values, HOW[entry.change]].filter(Boolean).join(', ')
        return { what: nameOf(point.slice(0, point.indexOf('/')), nameIn(point)), change }
      }
    }
  }
}

/** For example "AHU-1 supply fan". */
const nameOf = (equipment: string, part: string): string =>
  `${codeOf(equipment)} ${part.replaceAll('-', ' ')}`

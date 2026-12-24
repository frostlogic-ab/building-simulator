import type { ActivityEntry, Range, RealWeather, Value } from '../../../shared/api'
import { outdoorTemperature, roomTemperature as temperatureIn } from '../../building/conditions'
import { typeIn } from '../../equipment/type'
import type { Building } from '../../state/building'
import { roomTemperature } from '../systems'
import { headline } from './equipment'
import { changeOfGroup, type OneChange } from './groups'
import { PROTOCOLS } from './network'
import { type Point, pointsOf, reported, setpointsBySensor } from './points'
import { codeOf, dayInWords, formatValue, nameIn, spaced, words } from './words'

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
    const co2 = points.find(({ name }) => name === 'co2')
    return [
      { name: 'Measured', value: formatValue(reported(sensor), sensor.range) },
      ...(setpoint
        ? [{ name: 'Setpoint', value: formatValue(setpoint.values.commanded, setpoint.range) }]
        : []),
      ...(co2 ? [{ name: 'CO₂', value: formatValue(reported(co2), co2.range) }] : []),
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

/** The same, for a message about it. */
export interface MadeChange extends Change {
  readonly isUndo: boolean
  /** As `change`, without that it was undone. */
  readonly values: string
}

const HOW: Partial<Record<ActivityEntry['change'], string>> = {
  release: 'released',
  hand: 'in Hand',
  auto: 'back in Auto',
  protection: 'by its protection',
  'protection-ended': 'its protection has ended',
}

/** The same for the outdoor temperature, which has no equipment. */
const HOW_OUTDOORS: typeof HOW = { hand: 'by hand', auto: 'real weather again' }

/** What has come of equipment when a change of it was undone. */
const TAKEN_BACK: Partial<Record<ActivityEntry['change'], string>> = {
  added: 'put back',
  connected: 'connected again',
  disconnected: 'disconnected again',
  moved: 'moved back',
  removed: 'taken away again',
}

/** The last changes, the newest first. */
export const lastChanges = (building: Building, count: number): Change[] =>
  changesFrom(building, 0, count).map(({ time, who, what, change }) => ({
    time,
    who,
    what,
    change,
  }))

/** The changes after the `first` entries of the activity list, the newest first. */
export function changesFrom(building: Building, first: number, count = Infinity): MadeChange[] {
  const { activity, model } = building
  const changes: MadeChange[] = []
  let last = activity.length - 1
  while (last >= first && changes.length < count) {
    const entry = activity[last]
    if (!entry) break
    const group = changeOfGroup(building, last)
    last -= group?.count ?? 1
    const { what, change: values } = group ? groupInWords(entry, group) : inWords(entry)
    changes.push({
      time: entry.time.slice(11, 16),
      who: entry.who,
      what,
      change: entry.undo ? `${values}, undo` : values,
      isUndo: entry.undo === true,
      values: (entry.undo && TAKEN_BACK[entry.change]) || values,
    })
  }
  return changes

  function weatherInWords(weather: RealWeather | null): string {
    if (!weather) return 'By hand'
    const year = model.weather_years.find(({ id }) => id === weather.year)
    return `${year?.place ?? weather.year} from ${dayInWords(weather.from)}`
  }

  function inWords(entry: ActivityEntry): Pick<Change, 'what' | 'change'> {
    switch (entry.change) {
      case 'added':
      case 'moved':
      case 'removed':
        return {
          what: codeOf(entry.equipment),
          change: words(entry.change),
        }
      case 'replaced': {
        const [old, now] = [entry.old, entry.new].map((type) => typeIn(model, type)?.name)
        return {
          what: codeOf(entry.equipment),
          change: `${old ?? words(entry.old)} → ${now ?? words(entry.new)}`,
        }
      }
      case 'connected':
      case 'disconnected':
        return { what: words(entry.connection), change: words(entry.change) }
      case 'protocol': {
        const show = (isOn: boolean) => (isOn ? 'On' : 'Off')
        return {
          what: `${codeOf(entry.equipment)} ${PROTOCOLS[entry.protocol]}`,
          change: `${show(!entry.on)} → ${show(entry.on)}`,
        }
      }
      case 'weather':
        return {
          what: 'Weather',
          change: `${weatherInWords(entry.old)} → ${weatherInWords(entry.new)}`,
        }
      case 'size':
      case 'setting': {
        const id = entry.change === 'size' ? entry.size : entry.setting
        const found = model.equipment.find((it) => it.id === entry.equipment)
        const unit = (found?.sizes?.[id] ?? found?.settings?.[id])?.unit
        // A hand valve goes by its own name.
        if (id === 'open' && found) {
          const show = (value: Value) => formatValue(value, undefined, ['Shut', 'Open'])
          return { what: found.name, change: `${show(entry.old)} → ${show(entry.new)}` }
        }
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
        const how = point === 'outdoor/temperature' ? HOW_OUTDOORS : HOW
        const priority = entry.priority && `priority ${String(entry.priority)}`
        const change = [values, how[entry.change], priority].filter(Boolean).join(', ')
        const place = point.slice(0, point.indexOf('/'))
        const room = model.rooms.find(({ id }) => id === place)
        const name = nameIn(point)
        return { what: room ? `${room.name} ${spaced(name)}` : nameOf(place, name), change }
      }
    }
  }
}

const PERCENT: Range = { unit: '%', min: 0, max: 100 }

/** What one change did to several parts that belong together, such as both fans. */
function groupInWords(
  { change }: ActivityEntry,
  { equipment, name, old, new: now }: OneChange,
): Pick<Change, 'what' | 'change'> {
  const values = `${formatValue(old, PERCENT)} → ${formatValue(now, PERCENT)}`
  return {
    what: `${codeOf(equipment)} ${name.toLowerCase()}`,
    change: [values, HOW[change]].filter(Boolean).join(', '),
  }
}

/** For example "AHU-1 supply fan". */
const nameOf = (equipment: string, part: string): string => `${codeOf(equipment)} ${spaced(part)}`

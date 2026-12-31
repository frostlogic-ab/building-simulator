import type { Room, Week } from '../../shared/api'
import type { Building } from '../state/building'

const clamp01 = (value: number) => Math.min(1, Math.max(0, value))

const DAY = 86_400_000
const HOUR = 3_600_000

/**
 * Whether people are at work in a room that does not say when it is in use, with the lamps on:
 * weekdays from 07 to 19 (Sveby, as in the building file).
 */
export function isInUse(time: string): boolean {
  const moment = Date.parse(`${time}Z`)
  const day = new Date(moment).getUTCDay()
  const hour = (moment % DAY) / HOUR
  return day >= 1 && day <= 5 && hour >= 7 && hour < 19
}

/** The days as in the building file, from Sunday, as `getUTCDay` counts them. */
const DAYS: readonly (keyof Week)[] = [
  'sunday',
  'monday',
  'tuesday',
  'wednesday',
  'thursday',
  'friday',
  'saturday',
]

/** Whether a room is in use at this time: in its own hours, or else in the usual ones. */
export function isRoomInUse({ in_use: week }: Pick<Room, 'in_use'>, time: string): boolean {
  if (!week) return isInUse(time)
  const day = DAYS[new Date(`${time}Z`).getUTCDay()]
  const hours = day && week[day]
  // Both are written with two digits, so the texts have the order of the times.
  const now = time.slice(11, 16)
  return hours !== undefined && now >= hours.start && now < hours.end
}

/**
 * How many people the core has calculated for a room now. A recording from before the core told that
 * has only how many work there, and they are there while the room is in use.
 */
export function peopleIn({ points, peopleInRooms, time }: Building, room: Room): number {
  const told = peopleInRooms.get(room.id)
  if (told !== undefined) return told
  const working = points.get(`${room.id}/people`)?.true_value
  return typeof working === 'number' && (!room.in_use || isRoomInUse(room, time)) ? working : 0
}

/** The outdoor temperature in °C. */
export function outdoorTemperature({ points }: Building): number | undefined {
  const value = points.get('outdoor/temperature')?.true_value
  return typeof value === 'number' ? value : undefined
}

/** What the weather looks like. All of it follows what the core has calculated. */
export interface WeatherLook {
  /** The time of the weather, which has a date of its own. The sun stands as it does then. */
  time: string
  /** How much of the ground snow covers, from 0 to 1. */
  snowOnGround: number
  /** How hard it snows and rains, each from 0 to 1. */
  snow: number
  rain: number
  /** How much of the sky they cover, from 0 to 1. */
  clouds: number
  /** In m/s. */
  wind: number
}

/** This much snow covers everything, in cm. Less of it lies in patches. */
const COVERS = 1
/** What falls in an hour, in mm of water, when it looks two thirds as hard as it ever does. */
const [MUCH_SNOW, MUCH_RAIN] = [0.5, 1.8]

/** The first recordings do not say how much falls, what lies or what the sky is like. */
export function weatherLook({ weather }: Pick<Building, 'weather'>): WeatherLook {
  const known: Partial<Building['weather']> = weather
  const { snow_depth: depth = 0, snowfall = 0, rain = 0, clouds = 0 } = known
  return {
    time: weather.time,
    snowOnGround: clamp01(depth / COVERS),
    snow: 1 - Math.exp(-snowfall / MUCH_SNOW),
    rain: 1 - Math.exp(-rain / MUCH_RAIN),
    clouds: clamp01(clouds / 100),
    wind: weather.wind_speed,
  }
}

const smooth = (from: number, to: number, value: number) => {
  const share = clamp01((value - from) / (to - from))
  return share * share * (3 - 2 * share)
}

/** What the season does with the plants, each from 0 to 1. The days are those of Stockholm. */
export function seasonOf(time: string): { green: number; leaves: number; autumn: number } {
  const moment = new Date(`${time}Z`)
  const day = (moment.getTime() - Date.UTC(moment.getUTCFullYear(), 0, 1)) / DAY
  return {
    // Grass from the middle of April to the end of October
    green: smooth(95, 135, day) * (1 - smooth(275, 320, day)),
    // Birches from the first days of May to the middle of October
    leaves: smooth(115, 140, day) * (1 - smooth(270, 298, day)),
    autumn: smooth(248, 280, day),
  }
}

/** The share of the windows in the city with light in them. Most people sleep at night. */
export function cityAwakeAt(time: string): number {
  const hour = (Date.parse(`${time}Z`) % DAY) / HOUR
  const evening = 1 - smooth(21.5, 24, hour)
  const morning = smooth(5, 7.5, hour)
  return 0.05 + 0.33 * (hour < 12 ? morning : evening)
}

/**
 * The true temperature of a room in °C. `undefined` when neither the core nor a device in the room
 * tells it.
 */
export function roomTemperature(
  { model, points, roomTemperatures }: Building,
  room: string,
): number | undefined {
  const told = roomTemperatures.get(room)
  if (told !== undefined) return told
  for (const equipment of model.equipment) {
    if (equipment.room !== room) continue
    const value = points.get(`${equipment.id}/room-temperature`)?.true_value
    if (typeof value === 'number') return value
  }
  return undefined
}

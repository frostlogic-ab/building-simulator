import type { Building } from '../state/building'

const clamp01 = (value: number) => Math.min(1, Math.max(0, value))

const DAY = 86_400_000
const HOUR = 3_600_000

/**
 * Whether people are at work, with the lamps on. This is the use
 * that the rooms are planned for: weekdays from 07 to 19 (Sveby, as in the building file). It does
 * not follow the hours and the people that the core has for a room yet.
 */
export function isInUse(time: string): boolean {
  const moment = Date.parse(`${time}Z`)
  const day = new Date(moment).getUTCDay()
  const hour = (moment % DAY) / HOUR
  return day >= 1 && day <= 5 && hour >= 7 && hour < 19
}

/** The outdoor temperature in °C. */
export function outdoorTemperature({ points }: Building): number | undefined {
  const value = points.get('outdoor/temperature')?.true_value
  return typeof value === 'number' ? value : undefined
}

/** How much snow lies outside, from 0 to 1. It is all gone at 3.5 °C, as in the 3D design. */
export const snowOnGround = (celsius: number): number => clamp01((3.5 - celsius) / 5)

/** How hard it snows, from 0 to 1. It begins below 1 °C. */
export const snowInAir = (celsius: number): number => clamp01((1 - celsius) / 4)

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

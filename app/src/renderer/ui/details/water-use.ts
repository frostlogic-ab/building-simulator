import type { Building } from '../../state/building'
import type { Sample } from '../../state/history'
import { typeOf } from '../../equipment/type'
import { tapWaterOf } from '../../equipment/tap-water'
import { pointsOf } from './points'
import type { Line } from './trends'

const HOUR = 3600
const HOURS = 24
const LITRES_IN_M3 = 1000

/** How much water was used in one hour of the clock. */
export interface HourOfUse {
  /** When it began, in seconds after the midnight before the run. */
  readonly from: number
  readonly litres: number
}

/** What counts all the water that a piece of equipment lets in. Most have nothing that does. */
export function waterCounterOf(building: Building, equipment: string): Line | undefined {
  const { parts } = tapWaterOf(building.model)
  const hasMeter = typeOf(building.model, equipment)?.body.some(
    ({ id, type }) => type === 'flow-meter' && parts.has(`${equipment}/${id}`),
  )
  if (hasMeter !== true) return undefined
  const volume = pointsOf(building, equipment).find(
    ({ kind, range }) => kind === 'status' && range?.unit === 'm³',
  )
  return volume && { name: 'Measured', point: volume.id, version: 'measured' }
}

/**
 * The water used in each of the last 24 hours, the oldest first and the one that is not over yet
 * last. `samples` are what the meter showed in m³. An hour that nothing is known of is left out.
 */
export function useByHour(samples: readonly Sample[], startOfDay: number): HourOfUse[] {
  const latest = samples.at(-1)
  if (!latest) return []
  const hourOf = (seconds: number) => Math.floor((seconds + startOfDay) / HOUR)
  const last = hourOf(latest.seconds)
  const litres = new Map<number, number>()
  samples.forEach((now, i) => {
    const before = samples[i - 1]
    if (!before) return
    // A meter that starts again from 0 has counted what it shows since then.
    const used = (now.value < before.value ? now.value : now.value - before.value) * LITRES_IN_M3
    const [from, to] = [before.seconds + startOfDay, now.seconds + startOfDay]
    for (let hour = hourOf(before.seconds); hour * HOUR < to; hour++) {
      const inside = Math.min(to, (hour + 1) * HOUR) - Math.max(from, hour * HOUR)
      litres.set(hour, (litres.get(hour) ?? 0) + (used * inside) / (to - from))
    }
  })
  return [...litres]
    .filter(([hour]) => hour > last - HOURS && hour <= last)
    .map(([hour, used]) => ({ from: hour * HOUR, litres: used }))
}

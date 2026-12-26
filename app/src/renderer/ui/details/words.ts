import type { End, Model, PointId, Range, Value } from '../../../shared/api'
import { formatNumber } from '../format'

/** What stands where a point has no such value. */
export const NOTHING = '–'

/** Units that need other decimals than the range of the point gives. */
const DECIMALS: Partial<Record<string, number>> = {
  '°C': 1,
  '%': 0,
  kW: 1,
  MWh: 2,
  'm³': 2,
  people: 0,
  ppm: 0,
}

/** `room-co2` is room CO₂. */
export const spaced = (id: string): string => id.replaceAll('-', ' ').replace(/\bco2\b/, 'CO₂')

/** `heating-valve` is Heating valve. */
export function words(id: string): string {
  const text = spaced(id)
  return text.charAt(0).toUpperCase() + text.slice(1)
}

/** `ahu-1` is AHU-1, and `room-unit-1` is Room unit 1. A short word before the number is an abbreviation. */
export function codeOf(equipment: string): string {
  const [first = '', ...rest] = equipment.split('-')
  const isShort = first.length <= 3 && rest.length <= 1
  return isShort ? [first.toUpperCase(), ...rest].join('-') : words(equipment)
}

/** `a`, `a and b`, or `a, b and c`. */
export const listed = (names: readonly string[]): string =>
  [names.slice(0, -1).join(', '), names.at(-1) ?? ''].filter(Boolean).join(' and ')

/** What a pipe or a duct ends at, for example "Shut-off valve (outlet)". */
export function endInWords(
  { equipment, rooms }: Pick<Model, 'equipment' | 'rooms'>,
  { id, port }: End,
): string {
  const found = equipment.find((it) => it.id === id)
  if (found) return `${found.name} (${spaced(port)})`
  return rooms.find((it) => it.id === id)?.name ?? words(id)
}

/** The names of equipment, for example "Radiator and Shut-off valve". */
export const namesOf = ({ equipment }: Pick<Model, 'equipment'>, ids: readonly string[]): string =>
  listed(ids.map((id) => equipment.find((it) => it.id === id)?.name ?? id))

/** The name of a point in its equipment: `ahu-1/supply-air` gives `supply-air`. */
export const nameIn = (point: PointId): string => point.slice(point.indexOf('/') + 1)

/** So many decimals that a small change can be seen, but not the noise of a sensor. */
export function decimalsOf(range: Range | undefined): number {
  if (!range) return 1
  const span = range.max - range.min
  return DECIMALS[range.unit] ?? (span <= 10 ? 2 : span <= 100 ? 1 : 0)
}

/** `2019-07-22` is 22 Jul 2019. */
export function dayInWords(day: string): string {
  // Reading it as UTC keeps the time zone of this computer out of it.
  const [, date, month, year] = new Date(`${day}T00:00:00Z`).toUTCString().split(/,? /)
  return `${String(Number(date))} ${month ?? ''} ${year ?? ''}`
}

/** `switchWords` are for off and on. */
export function formatValue(
  value: Value | undefined,
  range: Range | undefined,
  switchWords: readonly [string, string] = ['Off', 'On'],
): string {
  if (value === undefined) return NOTHING
  if (typeof value === 'boolean') return switchWords[value ? 1 : 0]
  const number = formatNumber(value, decimalsOf(range))
  const unit = range?.unit === 'people' && number === '1' ? 'person' : (range?.unit ?? '')
  return `${number} ${unit}`.trimEnd()
}

import type { Hours, Schedule } from '../../../shared/bms-api'
import { formatNumber } from '../format'

export const DAYS = [
  'monday',
  'tuesday',
  'wednesday',
  'thursday',
  'friday',
  'saturday',
  'sunday',
] as const

export type Day = (typeof DAYS)[number]

/** The hours of one day as numbers. Half past seven is 7.5. */
export interface DayHours {
  readonly unitStart: number
  readonly start: number
  readonly end: number
}

/** The shortest time that the building can be open, in hours. */
const SHORTEST = 0.5

/** For a day that opens while the whole week is closed. */
const USUAL: DayHours = { unitStart: 4, start: 7, end: 19 }

export const nameOfDay = (day: Day): string => day.charAt(0).toUpperCase() + day.slice(1)

export function hoursOf(schedule: Schedule, day: Day): DayHours | undefined {
  const hours = schedule[day]
  if (!hours) return undefined
  return {
    unitStart: toNumber(hours.unit_start),
    start: toNumber(hours.start),
    end: toNumber(hours.end),
  }
}

/** The hours that most open days have. `undefined` when the whole week is closed. */
export function usualHours(schedule: Schedule): DayHours | undefined {
  const days = openDays(schedule).map(([, hours]) => hours)
  if (days.length === 0) return undefined
  const start = mostCommon(days.map((it) => it.start))
  return {
    unitStart: start - mostCommon(days.map(leadOf)),
    start,
    end: mostCommon(days.map((it) => it.end)),
  }
}

/** How long the unit runs before people come, in hours. */
export const leadOf = ({ unitStart, start }: DayHours): number => start - unitStart

/** Opens every open day at `start`. The unit still starts as long before that as it did. */
export function withStart(schedule: Schedule, start: number): Schedule {
  return changed(schedule, (hours) => ({
    unitStart: start - leadOf(hours),
    start,
    end: Math.max(hours.end, start + SHORTEST),
  }))
}

/** Closes every open day at `end`. */
export function withEnd(schedule: Schedule, end: number): Schedule {
  return changed(schedule, (hours) => {
    const start = Math.min(hours.start, end - SHORTEST)
    return { unitStart: start - leadOf(hours), start, end }
  })
}

/**
 * Lets the unit run for `lead` hours before people come. A day that has more or less than the usual
 * time, such as a Monday after a cold weekend, keeps that difference.
 */
export function withLead(schedule: Schedule, lead: number): Schedule {
  const usual = usualHours(schedule)
  if (!usual) return schedule
  const more = lead - leadOf(usual)
  return changed(schedule, (hours) => ({
    ...hours,
    unitStart: Math.min(hours.unitStart - more, hours.start),
  }))
}

/** Closes the building on a day, or opens it at the usual hours. */
export function withDayChanged(schedule: Schedule, day: Day): Schedule {
  const { [day]: old, ...others } = schedule
  return old ? others : { ...others, [day]: toHours(usualHours(schedule) ?? USUAL) }
}

/** When the unit starts, in words. Days that differ from the others are named. */
export function leadInWords(schedule: Schedule): string {
  const usual = usualHours(schedule)
  if (!usual) return 'The building is closed all week, and the unit stays stopped.'
  const before = (hours: DayHours) => `${formatNumber(leadOf(hours), 1).replace('.0', '')} h before`
  const others = openDays(schedule).filter(([, hours]) => leadOf(hours) !== leadOf(usual))
  const exceptions = others.map(([day, hours]) => `, and ${before(hours)} on ${nameOfDay(day)}`)
  return `The unit starts ${before(usual)} people come${exceptions.join('')}, so that the room is warm in time. It is stopped when the building is closed.`
}

/** 7.5 is "07:30". */
export function toTime(hours: number): string {
  const minutes = Math.round(hours * 60)
  const two = (value: number) => String(value).padStart(2, '0')
  return `${two(Math.floor(minutes / 60))}:${two(minutes % 60)}`
}

function toNumber(time: string): number {
  const [hours, minutes] = time.split(':').map(Number)
  return (hours ?? 0) + (minutes ?? 0) / 60
}

const toHours = ({ unitStart, start, end }: DayHours): Hours => ({
  unit_start: toTime(Math.max(unitStart, 0)),
  start: toTime(start),
  end: toTime(end),
})

function openDays(schedule: Schedule): [Day, DayHours][] {
  return DAYS.flatMap((day): [Day, DayHours][] => {
    const hours = hoursOf(schedule, day)
    return hours ? [[day, hours]] : []
  })
}

function changed(schedule: Schedule, change: (hours: DayHours) => DayHours): Schedule {
  return Object.fromEntries(openDays(schedule).map(([day, hours]) => [day, toHours(change(hours))]))
}

/** The first one of them when several are as common. */
function mostCommon(values: number[]): number {
  const count = (value: number) => values.filter((it) => it === value).length
  return values.reduce((best, value) => (count(value) > count(best) ? value : best))
}

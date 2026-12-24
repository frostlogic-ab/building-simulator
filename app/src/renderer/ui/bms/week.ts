import type { Hours, Rooms, Schedule } from '../../../shared/bms-api'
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

/** From one time that a person can choose to the next, in hours. */
export const STEP = 0.5
const NOON = 12
const MIDNIGHT = 24
/** The longest time that a person can let the unit run before people come, in hours. */
const LONGEST_LEAD = 6

/** The lowest and the highest value that a person can choose. */
export interface Limits {
  readonly min: number
  readonly max: number
}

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

/**
 * Between which hours each part of the week can be moved. A change within them takes nothing away
 * from another part of any day, so moving it back gives the old week. A unit that runs for 4 hours
 * before people come cannot do that when they come at 01:00, as it cannot start on the day before.
 */
export function limitsOf(schedule: Schedule): { start: Limits; end: Limits; lead: Limits } {
  const days = openDays(schedule).map(([, hours]) => hours)
  const usual = usualHours(schedule)
  /** How much longer than usual the unit runs before people come. */
  const more = (hours: DayHours) => leadOf(hours) - (usual ? leadOf(usual) : 0)
  return {
    start: inSteps(
      Math.max(0, ...days.map(leadOf)),
      Math.min(NOON, ...days.map(({ end }) => end - SHORTEST)),
    ),
    end: inSteps(Math.max(NOON, ...days.map(({ start }) => start + SHORTEST)), MIDNIGHT),
    lead: inSteps(
      Math.max(0, ...days.map((hours) => -more(hours))),
      Math.min(LONGEST_LEAD, ...days.map((hours) => hours.start - more(hours))),
    ),
  }
}

/** Opens every open day at `start`. The unit still starts as long before that as it did. */
export function withStart(schedule: Schedule, start: number): Schedule {
  const opened = within(limitsOf(schedule).start, start)
  return changed(schedule, (hours) => ({
    unitStart: opened - leadOf(hours),
    start: opened,
    // It only moves when the hours of the days differ very much.
    end: Math.max(hours.end, opened + SHORTEST),
  }))
}

/** Closes every open day at `end`. */
export function withEnd(schedule: Schedule, end: number): Schedule {
  const closed = within(limitsOf(schedule).end, end)
  return changed(schedule, (hours) => ({ ...hours, end: closed }))
}

/**
 * Lets the unit run for `lead` hours before people come. A day that has more or less than the usual
 * time, such as a Monday after a cold weekend, keeps that difference.
 */
export function withLead(schedule: Schedule, lead: number): Schedule {
  const usual = usualHours(schedule)
  if (!usual) return schedule
  const more = within(limitsOf(schedule).lead, lead) - leadOf(usual)
  return changed(schedule, (hours) => ({ ...hours, unitStart: hours.unitStart - more }))
}

/** Closes the building on a day, or opens it at the hours `before`, or else at the usual ones. */
export function withDayChanged(schedule: Schedule, day: Day, before?: Hours): Schedule {
  const { [day]: old, ...others } = schedule
  return old ? others : { ...others, [day]: before ?? toHours(usualHours(schedule) ?? USUAL) }
}

/**
 * When the unit starts, in words. Days that differ from the others are named. With `rooms`, the
 * radiators warm them, and the unit only gives them fresh air.
 */
export function leadInWords(schedule: Schedule, rooms?: Rooms): string {
  const usual = usualHours(schedule)
  if (!usual) return 'The building is closed all week, and the unit stays stopped.'
  const inHours = (time: number) => `${formatNumber(time, 1).replace('.0', '')} h before`
  const before = (hours: DayHours) => inHours(leadOf(hours))
  const others = openDays(schedule).filter(([, hours]) => leadOf(hours) !== leadOf(usual))
  const exceptions = others.map(([day, hours]) => `, and ${before(hours)} on ${nameOfDay(day)}`)
  if (rooms) {
    const isEarly = leadOf(usual) > 0 || others.length > 0
    return [
      isEarly
        ? `Ventilation starts ${before(usual)} people come${exceptions.join('')}.`
        : 'Ventilation runs in working hours.',
      'At night the rooms may cool by the amount you set.',
      `The radiators start to warm them ${inHours(rooms.warm_up_h)} people come.`,
    ].join(' ')
  }
  const isEarliest = openDays(schedule).some(([, { unitStart }]) => unitStart === 0)
  return [
    `The unit starts ${before(usual)} people come${exceptions.join('')}, so that the room is warm in time.`,
    ...(isEarliest ? ['It cannot start before midnight.'] : []),
    'It is stopped when the building is closed.',
  ].join(' ')
}

/** 7.5 is "07:30". */
export function toTime(hours: number): string {
  const minutes = Math.round(hours * 60)
  const two = (value: number) => String(value).padStart(2, '0')
  return `${two(Math.floor(minutes / 60))}:${two(minutes % 60)}`
}

const inSteps = (min: number, max: number): Limits => ({
  min: Math.ceil(min / STEP) * STEP,
  max: Math.floor(max / STEP) * STEP,
})

const within = ({ min, max }: Limits, value: number): number => Math.max(min, Math.min(max, value))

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

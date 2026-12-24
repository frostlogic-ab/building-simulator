import type { Schedule } from '../../../shared/bms-api'
import { html, setPressed, setText } from '../dom'
import { formatNumber } from '../format'
import { createSlider } from './controls'
import type { Context, Screen } from './screen'
import {
  DAYS,
  hoursOf,
  leadInWords,
  leadOf,
  limitsOf,
  nameOfDay,
  STEP,
  toTime,
  usualHours,
  withDayChanged,
  withEnd,
  withLead,
  withStart,
  type DayHours,
} from './week'
import { PERIODS, ROOMS_MODES } from './words'

const DAY = 24
/** How much colder a person can let the rooms get at night, in °C. */
const LARGEST_SETBACK = 6

/** When the building is open in each day of the week, and when the unit runs for that. */
export function createSchedule({ feed, send }: Context): Screen {
  let schedule: Schedule = {}
  /** The hours of the days that were closed here, so that a second click brings them back. */
  const before: Schedule = {}
  const change = (changed: Schedule) => {
    // The next change may come before the BMS has told of this one.
    schedule = changed
    return send({ type: 'set-schedule', schedule }, 'The schedule')
  }

  const days = DAYS.map((day) => {
    const button = html('button', { type: 'button' }, day.charAt(0).toUpperCase() + day.slice(1, 3))
    button.addEventListener('click', () => {
      const changed = withDayChanged(schedule, day, before[day])
      const { [day]: old } = schedule
      if (old) before[day] = old
      void change(changed)
    })
    const early = html('i', { class: 'early' })
    const open = html('i')
    return { day, button, early, open, bar: html('div', {}, early, open) }
  })
  const scale = [0, 6, 12, 18, 24].map((hour) => {
    const mark = html('span', {}, String(hour))
    mark.style.left = inPercent(hour)
    return mark
  })
  const week = html(
    'div',
    { class: 'week' },
    ...days.flatMap(({ button, bar }) => [button, bar]),
    html('div', { class: 'hours', 'aria-hidden': 'true' }, ...scale),
  )

  const first = limitsOf(schedule)
  const start = createSlider('Start', { ...first.start, step: STEP }, toTime, (value) =>
    change(withStart(schedule, value)),
  )
  const stop = createSlider('Stop', { ...first.end, step: STEP }, toTime, (value) =>
    change(withEnd(schedule, value)),
  )
  const lead = createSlider(
    'Unit starts earlier by',
    { ...first.lead, step: STEP },
    (value) => `${formatNumber(value, 1)} h`,
    (value) => change(withLead(schedule, value)),
  )

  const setback = createSlider(
    'Lower at night by',
    { min: 0, max: LARGEST_SETBACK, step: STEP },
    (value) => `${formatNumber(value, 1)} °C`,
    (value) => send({ type: 'set-night-setback', setback_k: value }, 'The night setback'),
  )

  const period = html('p', { class: 'muted' })
  const explanation = html('p', { class: 'muted' })
  const planned = html(
    'div',
    {},
    html('h3', {}, 'Working hours'),
    period,
    week,
    start.element,
    stop.element,
    lead.element,
    setback.element,
    explanation,
  )
  const none = html('p', { class: 'muted' }, 'This BMS only reads, so it has no schedule.')

  return {
    element: html('div', { class: 'schedule' }, planned, none),
    update: ({ control }) => {
      planned.hidden = !control
      none.hidden = Boolean(control)
      if (!control) return
      schedule = control.schedule
      const isEnabled = feed.status === 'running'
      period.hidden = !isEnabled
      const { rooms } = control
      const mode = rooms ? `. ${ROOMS_MODES[rooms.mode]}` : ''
      setText(period, `${PERIODS[control.period]}${mode}`)
      for (const { day, button, early, open } of days) {
        const hours = hoursOf(schedule, day)
        button.disabled = !isEnabled
        button.ariaLabel = `${nameOfDay(day)}, ${inWords(hours)}`
        setPressed(button, Boolean(hours))
        place(early, hours?.unitStart, hours?.start)
        place(open, hours?.start, hours?.end)
      }
      const usual = usualHours(schedule)
      const limits = limitsOf(schedule)
      start.show(usual?.start, isEnabled, limits.start)
      stop.show(usual?.end, isEnabled, limits.end)
      lead.show(usual && leadOf(usual), isEnabled, limits.lead)
      setback.element.hidden = !rooms
      setback.show(rooms?.night_setback_k, isEnabled)
      setText(explanation, leadInWords(schedule, rooms))
    },
  }
}

const inPercent = (hours: number): string => `${String((hours / DAY) * 100)}%`

const inWords = (hours: DayHours | undefined): string =>
  hours ? `open from ${toTime(hours.start)} to ${toTime(hours.end)}` : 'closed'

/** Shows a part of the day from one hour to another, or nothing when the building is closed. */
function place(part: HTMLElement, from = 0, to = 0): void {
  part.hidden = to <= from
  part.style.left = inPercent(from)
  part.style.right = inPercent(DAY - to)
}

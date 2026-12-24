import type { PointId } from '../../../shared/bms-api'
import { html } from '../dom'
import { createTrend, type Trend } from '../trend'
import type { Known, Stored } from './feed'
import type { Context, Screen } from './screen'
import { findPoint, formatValue, onTheWall, pointName } from './words'

const DAY_MS = 24 * 3600 * 1000
/** The shortest time between two requests for the stored values, in milliseconds of real time. */
const PAUSE = 500

/** What the BMS has stored of one point in the last 24 hours. */
export function createTrends({ feed }: Context, { project }: Known): Screen {
  const { trends, time_zone: zone } = project
  if (!trends || trends.points.length === 0) {
    const nothing = html('p', { class: 'muted' }, 'This BMS stores no values.')
    return { element: nothing, update: () => undefined }
  }
  const interval = trends.interval_s

  const choice = html(
    'select',
    {},
    ...trends.points.map((id) => html('option', { value: id }, pointName(id))),
  )
  const place = html('div')
  const none = html('p', { class: 'muted' }, 'Nothing is stored yet.')
  const history: { samples: { seconds: number; value: number }[] } = { samples: [] }
  let trend: Trend
  /** The time of the newest value that was asked for, in intervals. */
  let asked: number | undefined
  let isPausing = false
  /** Counts the choices, so that an answer for the point before this one is left out. */
  let chosen = 0

  function choose(): void {
    const id: PointId = choice.value
    const range = findPoint(project, id)?.range
    chosen += 1
    asked = undefined
    history.samples = []
    trend = createTrend(history, `${pointName(id)}, last 24 hours`, () => 0, {
      format: (value) => formatValue(value, range),
      // A reading can come a little late.
      longestGap: interval * 2.5,
    })
    place.replaceChildren(trend.element)
    showIfAny()
  }

  function showIfAny(): void {
    place.hidden = history.samples.length === 0
    none.hidden = !place.hidden
    trend.draw()
  }

  function take({ times_ms: times, values }: Stored): void {
    history.samples = times.map((time, index) => ({
      seconds: onTheWall(time, zone),
      value: values[index] ?? NaN,
    }))
    showIfAny()
  }

  function update({ time }: Known): void {
    choice.disabled = feed.status !== 'running'
    if (choice.disabled || time === null || isPausing) return
    const now = Math.floor(time / 1000 / interval)
    if (now === asked) return
    asked = now
    isPausing = true
    setTimeout(() => {
      isPausing = false
      // Time may have gone on, and stands still now.
      if (feed.known && place.checkVisibility()) update(feed.known)
    }, PAUSE)
    const choiceThen = chosen
    void feed
      .send({ type: 'get-trend', point: choice.value, from_ms: time - DAY_MS })
      .then((outcome) => {
        if (outcome.accepted && outcome.stored && choiceThen === chosen) take(outcome.stored)
      })
  }

  choice.addEventListener('change', () => {
    choose()
    isPausing = false
    if (feed.known) update(feed.known)
  })
  choose()

  return {
    element: html(
      'div',
      {},
      html('label', { class: 'choose-point' }, 'Point ', choice),
      none,
      place,
    ),
    update,
  }
}

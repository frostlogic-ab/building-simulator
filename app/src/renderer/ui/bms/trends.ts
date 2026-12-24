import type { PointId } from '../../../shared/bms-api'
import { html, setText } from '../dom'
import { createTrend, type Trend } from '../trend'
import type { Known, Stored } from './feed'
import type { Context, Screen } from './screen'
import { findPoint, formatValue, onTheWall, pointName } from './words'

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
  const none = html('p', { class: 'muted' })
  const history: { samples: { seconds: number; value: number }[] } = { samples: [] }
  let trend: Trend
  /** What `trend` shows. */
  let shown: Stored | undefined
  /** The time of the newest value that was asked for, in intervals. */
  let asked: number | undefined
  let isPausing = false

  function choose(): void {
    const id: PointId = choice.value
    const range = findPoint(project, id)?.range
    asked = undefined
    shown = undefined
    history.samples = []
    trend = createTrend(history, `${pointName(id)}, last 24 hours`, () => 0, {
      format: (value) => formatValue(value, range),
      // A reading can come a little late.
      longestGap: interval * 2.5,
    })
    place.replaceChildren(trend.element)
  }

  /** Shows what was read last, also when the BMS has stopped since. */
  function show(): void {
    const stored = feed.trend(choice.value)
    place.hidden = !stored || stored.times_ms.length === 0
    none.hidden = !place.hidden
    if (stored) setText(none, 'Nothing is stored yet.')
    else if (feed.status === 'running') setText(none, 'Reading the stored values.')
    else setText(none, 'The BMS must run to show the stored values of this point.')
    if (!stored || stored === shown) return
    shown = stored
    history.samples = stored.times_ms.map((time, index) => ({
      seconds: onTheWall(time, zone),
      value: stored.values[index] ?? NaN,
    }))
    trend.draw()
  }

  function update({ time }: Known): void {
    show()
    if (feed.status !== 'running' || time === null || isPausing) return
    const now = Math.floor(time / 1000 / interval)
    if (now === asked) return
    asked = now
    isPausing = true
    setTimeout(() => {
      isPausing = false
      // Time may have gone on, and stands still now.
      if (feed.known && element.checkVisibility()) update(feed.known)
    }, PAUSE)
    void feed.loadTrend(choice.value).then(show)
  }

  choice.addEventListener('change', () => {
    choose()
    isPausing = false
    if (feed.known) update(feed.known)
  })
  choose()

  const element = html(
    'div',
    {},
    html('label', { class: 'choose-point' }, 'Point ', choice),
    none,
    place,
  )
  return { element, update }
}

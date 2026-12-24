import type { PointId } from '../../../shared/bms-api'
import { html, setText } from '../dom'
import { createMark, createSlider, type Slider } from './controls'
import type { Known } from './feed'
import type { Context, Screen } from './screen'
import { findPoint, formatValue, nameOf, overviewRows, wanted } from './words'

/** The steps in which a person sets a room, in °C. A device can often tell a smaller difference. */
const STEP = 0.5
/** The warmest colour of `.scale-room`, in °C. The coldest one is for 0 °C. */
const WARMEST = 26

/** The main values of the building, and the setpoint of the room. */
export function createOverview({ feed, send }: Context, first: Known): Screen {
  const rows = overviewRows(first, feed.status).map(({ name }) => {
    const reads = html('td')
    const asksFor = html('span')
    const note = html('small')
    const mark = createMark()
    const row = html(
      'tr',
      {},
      html('th', { scope: 'row' }, name),
      reads,
      html('td', {}, asksFor, note),
      html('td', {}, mark.element),
    )
    return { row, reads, asksFor, note, mark }
  })
  const table = html(
    'table',
    { class: 'overview' },
    html('thead', {}, headings('Device', 'Reads', 'Asks for', 'Contact')),
    html('tbody', {}, ...rows.map(({ row }) => row)),
  )

  const rooms = first.project.devices.flatMap(({ id: device, points }) => {
    const point = points.find(({ id }) => id === `${device}/room-temperature`)
    if (!point) return []
    const colour = html('i', { class: 'scale-room', 'aria-hidden': 'true' })
    const value = html('span')
    const tile = html('li', {}, html('span', {}, nameOf(device)), html('b', {}, colour, value))
    return [{ point, colour, value, tile }]
  })

  // The BMS only tells which point it is after its first reading.
  const place = html('div')
  let setpoint: { id: PointId; slider: Slider } | undefined
  function findSetpoint({ project, control }: Known): typeof setpoint {
    const point = control && findPoint(project, control.room_setpoint)
    if (!point?.range) return undefined
    const { id, range } = point
    const slider = createSlider(
      'Room setpoint',
      { ...range, step: Math.max(range.step, STEP) },
      (value) => formatValue(value, range),
      (value) => send({ type: 'set-setpoint', point: id, value }, 'The room setpoint'),
    )
    place.replaceChildren(slider.element)
    return { id, slider }
  }

  const element = html('div', {}, html('h3', {}, 'Building'), table)
  if (rooms.length > 0) {
    const tiles = html('ul', { class: 'room-tiles' }, ...rooms.map(({ tile }) => tile))
    element.append(html('h3', {}, 'Rooms'), tiles)
  }
  element.append(place)

  return {
    element,
    update: (known) => {
      overviewRows(known, feed.status).forEach(({ reads, asksFor, note, mark }, index) => {
        const row = rows[index]
        if (!row) return
        setText(row.reads, reads)
        setText(row.asksFor, asksFor)
        setText(row.note, note)
        row.mark.show(mark)
      })
      for (const { point, colour, value } of rooms) {
        const now = known.points[point.id]?.value
        setText(value, formatValue(now, point.range))
        colour.hidden = typeof now !== 'number'
        const share = Math.min(Math.max(Number(now) / WARMEST, 0), 1)
        colour.style.backgroundPosition = `${String(share * 100)}% 0`
      }
      setpoint ??= findSetpoint(known)
      if (!setpoint) return
      const now = wanted(known.points[setpoint.id])
      setpoint.slider.show(typeof now === 'number' ? now : undefined, feed.status === 'running')
    },
  }
}

export const headings = (...names: string[]): HTMLElement =>
  html('tr', {}, ...names.map((name) => html('th', { scope: 'col' }, name)))

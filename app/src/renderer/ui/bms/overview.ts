import { html, setText } from '../dom'
import { createMark, createSlider } from './controls'
import type { Known } from './feed'
import { createHeatingCurve } from './heating-curve'
import { createRooms } from './rooms'
import type { Context, Screen } from './screen'
import { findPoint, formatValue, overviewRows, wanted } from './words'

/** The steps in which a person sets a room, in °C. A device can often tell a smaller difference. */
const STEP = 0.5

/** The main values of the building, its heating curve and its rooms. */
export function createOverview(context: Context): Screen {
  const element = html('div')
  let parts: Screen[] = []
  let made: string | undefined

  return {
    element,
    update: (known) => {
      // The BMS only tells how it runs the building after its first reading, and a person can add
      // to that while it runs.
      const shape = shapeOf(known)
      if (made !== shape) {
        made = shape
        const { control } = known
        const table = createTable(context, known)
        const curve = control?.heating_curve && createHeatingCurve(context, control.heating_curve)
        const rooms = createRooms(context, known)
        const setpoint = createSetpoint(context, known)
        parts = [table, curve, rooms, setpoint].filter((it) => it !== undefined)
        const top = [table, curve].flatMap((it) => (it ? [it.element] : []))
        const others = [rooms, setpoint].flatMap((it) => (it ? [it.element] : []))
        const columns = html('div', { class: curve ? 'columns' : '' }, ...top)
        element.replaceChildren(columns, ...others)
      }
      for (const part of parts) part.update(known)
    },
  }
}

/** What the screen is built from. The values in it can change without a new one. */
function shapeOf({ control }: Known): string {
  const curve = control?.heating_curve?.supply_setpoint
  return JSON.stringify([curve, control?.rooms?.rooms, control?.room_setpoint])
}

function createTable({ feed }: Context, first: Known): Screen {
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
  return {
    element: html('div', {}, html('h3', {}, 'Building'), table),
    update: (known) => {
      overviewRows(known, feed.status).forEach(({ reads, asksFor, note, mark }, index) => {
        const row = rows[index]
        if (!row) return
        setText(row.reads, reads)
        setText(row.asksFor, asksFor)
        setText(row.note, note)
        row.mark.show(mark)
      })
    },
  }
}

/** The setpoint of the one room that the unit has. */
function createSetpoint({ feed, send }: Context, { project, control }: Known): Screen | undefined {
  const point = control?.room_setpoint && findPoint(project, control.room_setpoint)
  if (!point || !point.range) return undefined
  const { id, range } = point
  const slider = createSlider(
    'Room setpoint',
    { ...range, step: Math.max(range.step, STEP) },
    (value) => formatValue(value, range),
    (value) => send({ type: 'set-setpoint', point: id, value }, 'The room setpoint'),
  )
  // Only BACnet has priorities, so only there another value can come back.
  const canLetGo = point.place.type === 'object'
  const letGo = html('button', { type: 'button', class: 'let-go' }, 'Let go')
  letGo.title = 'The setpoint is then what someone else asked for, or that of the room unit itself.'
  letGo.addEventListener('click', () => {
    void send({ type: 'let-go', point: id }, 'The room setpoint')
  })
  return {
    element: html('div', {}, slider.element, letGo),
    update: ({ points }) => {
      const now = wanted(points[id])
      const isRunning = feed.status === 'running'
      slider.show(typeof now === 'number' ? now : undefined, isRunning)
      letGo.hidden = !canLetGo || points[id]?.asked_for === undefined
      letGo.disabled = !isRunning
    },
  }
}

export const headings = (...names: string[]): HTMLElement =>
  html('tr', {}, ...names.map((name) => html('th', { scope: 'col' }, name)))

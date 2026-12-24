import type { Building } from '../../state/building'
import { html, setText } from '../dom'
import { prioritiesInWords, type PointPriorities, type PriorityRow } from './priorities'
import { Rows, type Line } from './rows'

/** The name of a point, or one of those who wrote to it. */
type Shown = PointPriorities | PriorityRow

/** Who has written to each point of a device, and who wins. It hides when there is nothing. */
export function createPrioritiesTable(equipment: string) {
  const lines = html('tbody')
  const heads = ['Priority', 'Written by', 'Value']
  const element = html(
    'section',
    { class: 'priorities', 'aria-label': 'Who decides' },
    html('h3', {}, 'Who decides'),
    html(
      'table',
      { class: 'registers' },
      html('thead', {}, html('tr', {}, ...heads.map((it) => html('th', { scope: 'col' }, it)))),
      lines,
    ),
    html(
      'p',
      { class: 'muted' },
      'The lowest number wins. This app and programs that speak Modbus TCP write with 16.',
    ),
  )
  const rows = new Rows(lines, (id) => (id.includes('@') ? createWriter() : createPoint()))
  return {
    element,
    update: (building: Building) => {
      const points = prioritiesInWords(building, equipment)
      element.hidden = points.length === 0
      rows.update(
        points.flatMap((it): Shown[] => [it, ...it.rows]),
        (row, it) => {
          row.update(it)
        },
      )
    },
  }
}

interface Row extends Line {
  update(shown: Shown): void
}

function createPoint(): Row {
  const [name, overruled] = [html('span'), html('small')]
  const cell = html('th', { scope: 'colgroup', colspan: '3' }, name, overruled)
  return {
    element: html('tr', { class: 'point' }, cell),
    update: (shown) => {
      if (!('rows' in shown)) return
      setText(name, shown.name)
      setText(overruled, shown.overruled ?? '')
    },
  }
}

function createWriter(): Row {
  const [priority, who, mark, value] = [html('code'), html('span'), html('em'), html('td')]
  const element = html(
    'tr',
    {},
    html('td', {}, priority),
    html('th', { scope: 'row' }, who, ' ', mark),
    value,
  )
  return {
    element,
    update: (shown) => {
      if ('rows' in shown) return
      element.classList.toggle('in-force', shown.isInForce)
      setText(priority, shown.priority === undefined ? '' : String(shown.priority))
      setText(who, shown.who)
      setText(mark, shown.isInForce ? 'in force' : '')
      setText(value, shown.value)
    },
  }
}

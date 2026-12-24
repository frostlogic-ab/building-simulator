import { html, setText } from '../dom'
import { createMark } from './controls'
import type { Known } from './feed'
import { headings } from './overview'
import type { Context, Screen } from './screen'
import { contactMark, headline, nameOf, PROTOCOLS } from './words'

/** Every device, how the BMS reaches it, and whether it answers. */
export function createDevices({ feed }: Context, first: Known): Screen {
  const rows = first.project.devices.map(({ id, name, protocol, address }) => {
    const reads = html('td')
    const mark = createMark()
    const problem = html('small')
    const row = html(
      'tr',
      {},
      html('th', { scope: 'row' }, nameOf(id), html('small', {}, name)),
      html('td', {}, html('i', { class: `protocol-dot ${protocol}` }), PROTOCOLS[protocol]),
      html('td', {}, html('code', {}, address)),
      reads,
      html('td', {}, mark.element, problem),
    )
    return { id, row, reads, mark, problem }
  })
  const element = html(
    'table',
    { class: 'devices' },
    html('thead', {}, headings('Device', 'Protocol', 'Address', 'Reads', 'Contact')),
    html('tbody', {}, ...rows.map(({ row }) => row)),
  )
  return {
    element,
    update: (known) => {
      for (const { id, reads, mark, problem } of rows) {
        const state = known.devices[id]
        setText(reads, headline(known, id))
        mark.show(contactMark(state?.contact, feed.status, 'devices'))
        setText(problem, state?.problem ?? '')
      }
    },
  }
}

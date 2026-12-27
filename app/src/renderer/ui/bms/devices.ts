import { html, setText } from '../dom'
import { createQuestion } from './certificate'
import { createMark } from './controls'
import type { Known } from './feed'
import { headings } from './overview'
import type { Context, Screen } from './screen'
import { createSearch } from './search'
import { contactMark, headline, inNetwork, nameOf, PROTOCOLS } from './words'

/** Every device, how the BMS reaches it, and whether it answers. New ones can be added. */
export function createDevices(context: Context, first: Known): Screen {
  const { feed } = context
  const rows = first.project.devices.map((device) => {
    const { id, name, protocol, address } = device
    const reads = html('td')
    const mark = createMark()
    const problem = html('small')
    const row = html(
      'tr',
      {},
      html('th', { scope: 'row' }, nameOf(id), html('small', {}, name)),
      html('td', {}, html('i', { class: `protocol-dot ${protocol}` }), PROTOCOLS[protocol]),
      html('td', {}, html('code', { title: address }, inNetwork(device))),
      reads,
      html('td', {}, mark.element, problem),
    )
    const question = createQuestion(feed)
    const asking = html('tr', { class: 'asking' }, html('td', { colspan: '5' }, question.element))
    return { id, elements: [row, asking], reads, mark, problem, question, asking }
  })
  const table = html(
    'table',
    { class: 'devices' },
    html('thead', {}, headings('Device', 'Protocol', 'Address', 'Reads', 'Contact')),
    html('tbody', {}, ...rows.flatMap(({ elements }) => elements)),
  )
  const search = createSearch(context)
  return {
    element: html('div', {}, table, search.element),
    update: (known) => {
      search.update(known)
      for (const { id, reads, mark, problem, question, asking } of rows) {
        const state = known.devices[id]
        setText(reads, headline(known, id))
        mark.show(contactMark(state?.contact, feed.status, 'devices'))
        setText(problem, state?.problem ?? '')
        // A BMS that has stopped cannot take the answer.
        const certificate = feed.status === 'running' ? state?.certificate : undefined
        asking.hidden = certificate === undefined
        question.show(certificate)
      }
    },
  }
}

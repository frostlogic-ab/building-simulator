import type { FileFormat } from '../../../shared/api'
import type { Building } from '../../state/building'
import type { Store } from '../../state/store'
import { html, setText } from '../dom'
import { saveFile } from '../save-file'
import { networkInWords, type RegisterRow } from './network'
import { createPrioritiesTable } from './priorities-table'
import { Rows, type Tab } from './rows'

const FORMATS: readonly { format: FileFormat; type: 'text/csv' | 'application/json' }[] = [
  { format: 'csv', type: 'text/csv' },
  { format: 'json', type: 'application/json' },
]

/** How to reach a device over the network. `say` tells the user something in a sentence. */
export function createNetworkTab(id: string, store: Store, say: (text: string) => void): Tab {
  const dot = html('i')
  const protocol = html('b')
  const address = html('code')
  const mark = html('i', { 'aria-hidden': 'true' })
  const answer = html('span')
  const where = html(
    'div',
    { class: 'address' },
    dot,
    html('div', {}, protocol, address),
    html('p', { class: 'contact' }, mark, answer),
  )
  const who = html('dd')
  const answering = html(
    'dl',
    { class: 'values' },
    html('div', {}, html('dt', {}, 'Who answers'), who),
  )

  const lines = html('tbody')
  const valueHead = html('th', { scope: 'col' }, 'Value')
  const heads = [
    ...['Register', 'Point'].map((name) => html('th', { scope: 'col' }, name)),
    valueHead,
  ]
  const table = html(
    'table',
    { class: 'registers' },
    html('thead', {}, html('tr', {}, ...heads)),
    lines,
  )
  const rows = new Rows(lines, createRow)
  const note = html('p', { class: 'muted' })
  const priorities = createPrioritiesTable(id)

  const buttons = [
    { whose: 'This device', device: id },
    { whose: 'All devices', device: undefined },
  ].flatMap(({ whose, device }) =>
    FORMATS.map(({ format, type }) => {
      const name = `${whose}, ${format.toUpperCase()}`
      const button = html('button', { type: 'button' }, name)
      button.addEventListener('click', () => {
        const command = { type: 'export-addresses', format, ...(device && { device }) } as const
        void store.commands.send(command).then((outcome) => {
          if (!outcome.accepted) say(`The address list was not exported: ${outcome.reason}.`)
          else saveFile(`${device ?? 'addresses'}.${format}`, outcome.text ?? '', type)
        })
      })
      return button
    }),
  )
  const files = html(
    'section',
    { class: 'export' },
    html('h3', {}, 'Export the address list'),
    html('div', {}, ...buttons),
  )
  const nothing = html('p', { class: 'muted' }, 'It has no points on the network.')

  return {
    elements: [where, answering, table, note, priorities.element, files, nothing],
    update: (building: Building) => {
      priorities.update(building)
      const shown = networkInWords(
        building,
        id,
        store.status === 'running' || store.status === 'replay',
      )
      for (const it of [where, answering, table, note, files]) it.hidden = !shown
      nothing.hidden = shown !== undefined
      // The core has the addresses of the building that runs, and not those of a recording.
      for (const button of buttons) button.disabled = store.status === 'replay'
      if (!shown) return
      dot.className = `protocol-dot ${shown.protocol}`
      setText(protocol, shown.protocolName)
      setText(address, shown.address)
      mark.className = `state-mark ${shown.answers ? 'good' : 'bad'}`
      setText(answer, shown.answers ? 'Answers' : 'Silent')
      setText(who, shown.own ? 'Its own program' : 'The simulator')
      valueHead.hidden = shown.own
      setText(
        note,
        `Listens on this computer only. Any program on it that speaks ${shown.protocolName} can connect.` +
          (shown.also ? ` Also on ${shown.also}.` : '') +
          (shown.own ? ' Only the program of the device knows what is in its registers.' : ''),
      )
      rows.update(shown.rows, (row, it) => {
        row.update(it)
      })
    },
  }
}

function createRow() {
  const [register, name, access, value] = [html('code'), html('span'), html('em'), html('td')]
  const element = html(
    'tr',
    {},
    html('td', {}, register),
    html('th', { scope: 'row' }, name, ' ', access),
    value,
  )
  return {
    element,
    update: (row: RegisterRow) => {
      setText(register, row.register)
      setText(name, row.name)
      setText(access, row.access)
      access.className = row.access
      value.hidden = row.value === undefined
      setText(value, row.value ?? '')
    },
  }
}

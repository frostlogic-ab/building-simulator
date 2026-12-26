import type { FileFormat, ProtocolName } from '../../../shared/api'
import type { Building } from '../../state/building'
import type { Store } from '../../state/store'
import type { Changes } from '../changes'
import { html, setPressed, setText } from '../dom'
import { saveFile } from '../save-file'
import { Asked } from './asked'
import { protocolHint } from './hints'
import {
  type NetworkInWords,
  networkInWords,
  type PointRow,
  PROTOCOLS,
  type ProtocolRow,
} from './network'
import { createPrioritiesTable } from './priorities-table'
import { Rows, type Tab } from './rows'

const FORMATS: readonly { format: FileFormat; type: 'text/csv' | 'application/json' }[] = [
  { format: 'csv', type: 'text/csv' },
  { format: 'json', type: 'application/json' },
]

/**
 * How to reach a device over the network, and what it speaks there. `access` lets other computers in.
 * `say` tells the user something in a sentence.
 */
export function createNetworkTab(
  id: string,
  store: Store,
  changes: Changes,
  access: Tab,
  say: (text: string) => void,
  isUsedByBms: (id: string, protocol: ProtocolName) => boolean,
): Tab {
  const mark = html('i', { 'aria-hidden': 'true' })
  const answer = html('span')
  const contact = html('p', { class: 'contact' }, mark, answer)
  const who = html('dd')
  const answering = html(
    'dl',
    { class: 'values' },
    html('div', {}, html('dt', {}, 'Who answers'), who),
  )
  const spoken = html('div', { class: 'protocols', role: 'group', 'aria-label': 'Protocols' })
  const protocols = new Rows(spoken, (protocol) =>
    createProtocol(id, protocol as ProtocolName, changes, isUsedByBms),
  )

  /** The protocol that the user wants to see the points of. */
  let chosen: ProtocolName | undefined
  let shownProtocol: ProtocolName | undefined
  let newest: Building | undefined
  const choice = html('div', { class: 'choice', role: 'group', 'aria-label': 'Addresses for' })
  const choices = new Rows(choice, (protocol) => {
    const button = html('button', { type: 'button' }, PROTOCOLS[protocol as ProtocolName])
    button.addEventListener('click', () => {
      chosen = protocol as ProtocolName
      if (newest) update(newest)
    })
    return { element: button }
  })

  const lines = html('tbody')
  const placeHead = html('th', { scope: 'col' })
  const valueHead = html('th', { scope: 'col' })
  const nameHead = html('th', { scope: 'col' })
  const table = html(
    'table',
    { class: 'registers' },
    html('thead', {}, html('tr', {}, placeHead, nameHead, valueHead)),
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
        // The file of one device has the protocol that is shown.
        const protocol = device && shownProtocol
        const isForOthers = store.openOn !== undefined
        const command = {
          type: 'export-addresses',
          format,
          ...(device && { device }),
          ...(protocol && { protocol }),
          ...(isForOthers && { for_others: true }),
        } as const
        void store.commands.send(command).then((outcome) => {
          if (!outcome.accepted) {
            say(`The address list was not exported: ${outcome.reason}.`)
            return
          }
          // As `bsim-core addresses --out` does, the usual protocol goes without its name.
          const ending = protocol && protocol !== 'modbus-tcp' ? `-${protocol}` : ''
          saveFile(`${device ?? 'addresses'}${ending}.${format}`, outcome.text ?? '', type)
        })
      })
      return { button, device }
    }),
  )
  const about = html('p', { class: 'muted' })
  const files = html(
    'section',
    { class: 'export' },
    html('h3', {}, 'Export the address list'),
    about,
    html('div', {}, ...buttons.map(({ button }) => button)),
  )
  const nothing = html('p', { class: 'muted' }, 'It has no points on the network.')

  function update(building: Building): void {
    newest = building
    priorities.update(building)
    const isRunning = store.status === 'running' || store.status === 'replay'
    const shown = networkInWords(building, id, isRunning, chosen)
    shownProtocol = shown?.shown
    for (const it of [contact, answering, spoken, note, files]) it.hidden = !shown
    nothing.hidden = shown !== undefined
    choice.hidden = table.hidden = !shown?.shown
    access.update(building)
    if (!shown) return

    // The core has the addresses of the building that runs, and not those of a recording.
    const isReplay = store.status === 'replay'
    for (const { button, device } of buttons)
      button.disabled =
        isReplay || (device !== undefined && (!shown.shown || shown.isGateway === true))
    mark.className = `state-mark ${shown.answers ? 'good' : 'bad'}`
    setText(answer, shown.answers ? 'Answers' : 'Silent')
    setText(who, shown.own ? 'Its own program' : 'The simulator')
    protocols.update(shown.protocols, (row, it) => {
      row.update(it, shown.canChoose, building)
    })

    const on = shown.protocols.filter(({ address }) => address !== '')
    choice.hidden = on.length < 2
    choices.update(on, ({ element }, it) => {
      setPressed(element, it.id === shown.shown)
    })
    setText(placeHead, shown.placeName)
    setText(nameHead, shown.isGateway ? 'Device' : 'Point')
    setText(valueHead, shown.isGateway ? 'State' : 'Value')
    valueHead.hidden = shown.own
    setText(note, `${noteFor(on, store.openOn, shown.own)}${noteOnGateway(shown)}`)
    const name = shown.shown && PROTOCOLS[shown.shown]
    setText(
      about,
      [
        on.length > 1 && name ? `The file for this device is for ${name}, as shown above.` : '',
        store.openOn === undefined ? '' : 'It has the addresses for other computers.',
      ]
        .filter(Boolean)
        .join(' '),
    )
    about.hidden = about.textContent === ''
    rows.update(shown.rows, (row, it) => {
      row.update(it)
    })
  }

  return {
    elements: [
      contact,
      spoken,
      answering,
      choice,
      table,
      note,
      priorities.element,
      ...access.elements,
      files,
      nothing,
    ],
    update,
  }
}

/** Who can connect. */
function noteFor(on: readonly ProtocolRow[], openOn: string | undefined, own: boolean): string {
  const ofProgram = 'Only the program of the device knows what is in its registers.'
  if (own) return `Listens on this computer only. ${ofProgram}`
  if (on.length === 0)
    return 'It speaks no protocol now, so nothing can reach it, not even the BMS.'
  const names = on.map(({ name }) => name).join(' or ')
  if (openOn === undefined)
    return `Listens on this computer only. Any program on it that speaks ${names} can connect.`
  const login = on.some(({ id }) => id === 'opc-ua')
    ? ` Over ${PROTOCOLS['opc-ua']} they need the name and password in opcua/user.json, which is with your settings on this computer.`
    : ''
  return `Listens on the local network too. Anyone there with a program that speaks ${names} can connect.${login}`
}

/** What is special about a gateway, and about a device behind one. */
function noteOnGateway({ behind, isGateway }: NetworkInWords): string {
  if (isGateway)
    return ' The unit number in each request says which device it is for. They are asked one at a time.'
  if (behind === undefined) return ''
  return ` Over Modbus it is behind ${behind}, so each request needs its unit number.`
}

/** A protocol with its addresses, and a switch for it. */
function createProtocol(
  equipment: string,
  protocol: ProtocolName,
  changes: Changes,
  isUsedByBms: (id: string, protocol: ProtocolName) => boolean,
) {
  const name = PROTOCOLS[protocol]
  const address = html('code')
  const forOthers = html('code')
  const others = html('small', {}, 'From other computers: ', forOthers)
  const problem = html('small', { class: 'problem-here' })
  const input = html('input', { type: 'checkbox', role: 'switch', 'aria-label': name })
  const toggle = html('label', { class: 'switch' }, input, html('i', { 'aria-hidden': 'true' }))
  const asked = new Asked<boolean>()
  let isOn = false
  input.addEventListener('change', () => {
    const on = input.checked
    const answer = changes.make(
      { type: 'set-protocol', equipment, protocol, on },
      protocolHint(protocol, on, isUsedByBms(equipment, protocol)),
    )
    void asked
      .ask(on, answer, () => changes.building)
      .then(() => {
        if (changes.building) input.checked = asked.shown(isOn, changes.building)
      })
  })
  const element = html(
    'div',
    { class: 'address' },
    html('i', { class: `protocol-dot ${protocol}`, 'aria-hidden': 'true' }),
    html('div', {}, html('b', {}, name), address, others, problem),
    toggle,
  )
  return {
    element,
    update: (row: ProtocolRow, canChoose: boolean, building: Building) => {
      isOn = row.isOn
      input.checked = asked.shown(isOn, building)
      input.disabled = changes.areOff
      toggle.hidden = !canChoose
      element.classList.toggle('off', !row.isOn)
      setText(address, row.address || (row.isOn ? '' : 'Off'))
      setText(forOthers, row.addressForOthers)
      others.hidden = row.addressForOthers === ''
      setText(problem, row.problem)
      problem.hidden = row.problem === ''
    },
  }
}

function createRow() {
  const [place, name, access, value] = [html('code'), html('span'), html('em'), html('td')]
  const element = html(
    'tr',
    {},
    html('td', {}, place),
    html('th', { scope: 'row' }, name, ' ', access),
    value,
  )
  return {
    element,
    update: (row: PointRow) => {
      setText(place, row.place)
      setText(name, row.name)
      setText(access, row.access ?? '')
      access.className = row.access ?? ''
      value.hidden = row.value === undefined
      setText(value, row.value ?? '')
    },
  }
}

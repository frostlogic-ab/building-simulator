import type { NetworkInterface } from '../../shared/api'
import type { Store } from '../state/store'
import { html, setText } from './dom'
import type { Tab } from './details/rows'
import './network-access.css'

export const SETTING = 'Allow connections from the local network'

/** An address that the computer gave itself, because no network gave it one. */
export const hasNoNetwork = ({ address }: NetworkInterface): boolean =>
  address.startsWith('169.254.')

/** What the setting is at. `openOn` is the address at which others can connect. */
export const accessInWords = (openOn: string | undefined): string =>
  openOn === undefined
    ? 'Only programs on this computer can connect.'
    : `Others can connect at ${openOn}, until you close the building.`

/** Who can connect to the devices: a part of a panel to change it, and the question before that. */
export interface NetworkAccess {
  readonly dialog: HTMLDialogElement
  /** Makes one more of these parts. All show the same. */
  createSetting(): Tab
}

/** `say` tells the user something in a sentence. */
export function createNetworkAccess(store: Store, say: (text: string) => void): NetworkAccess {
  const { dialog, ask } = createQuestion(store, say)

  function createSetting(): Tab {
    const note = html('small')
    const input = html('input', { type: 'checkbox', role: 'switch', 'aria-label': SETTING })
    const label = html(
      'label',
      { class: 'switch' },
      html('span', {}, SETTING, note),
      input,
      html('i', { 'aria-hidden': 'true' }),
    )
    const show = () => {
      const isOpen = store.openOn !== undefined
      input.checked = isOpen
      // It can always be closed, also while a recording is shown.
      input.disabled = !isOpen && store.status !== 'running'
      setText(note, accessInWords(store.openOn))
      note.className = isOpen ? 'open' : ''
    }
    input.addEventListener('change', () => {
      const isWanted = input.checked
      // It is only open when the core says so.
      show()
      if (isWanted) void ask()
      else void close()
    })
    return {
      elements: [html('section', { class: 'access' }, html('h3', {}, 'Other computers'), label)],
      update: show,
    }
  }

  async function close(): Promise<void> {
    const outcome = await store.commands.send({ type: 'close-network' })
    say(
      outcome.accepted
        ? 'Only programs on this computer can connect now. The connections of the others have ended.'
        : `The network is still open: ${outcome.reason}.`,
    )
  }

  return { dialog, createSetting }
}

/**
 * What the system asks after the devices are opened, and why. Only macOS can show a text of ours in
 * its own question: see `extendInfo` in electron-builder.config.mjs.
 */
export function systemQuestion(platform: string): string {
  if (platform === 'darwin') {
    return 'macOS may ask whether Building Simulator may find devices on your local network. It asks because the simulated devices answer other computers there. If you do not allow it, those computers get no answer over BACnet. You can change it in System Settings > Privacy & Security > Local Network.'
  }
  return 'The firewall may ask whether to allow bsim-core. That is the part of Building Simulator that runs the devices, and it asks because other computers are to connect to them. If you do not allow it, they cannot connect. You can change it in Windows Security > Firewall & network protection > Allow an app through firewall.'
}

/** The warning, with the choice of the network card. */
function createQuestion(store: Store, say: (text: string) => void) {
  const list = html('div', { class: 'cards' })
  const cards = html('fieldset', {}, html('legend', {}, 'Over which network?'), list)
  const problem = html('p', { class: 'note', role: 'alert' })
  // The one that opens nothing has the focus, so that a key pressed too early does not.
  const refuse = html(
    'button',
    { type: 'button', class: 'side-action', autofocus: '' },
    'Keep it closed',
  )
  const allow = html('button', { type: 'button', class: 'main-action' }, 'Allow connections')
  const dialog = html(
    'dialog',
    { class: 'permission network-access', 'aria-labelledby': 'network-access-title' },
    html('h2', { id: 'network-access-title' }, 'Allow connections from the local network?'),
    html(
      'p',
      {},
      'Anyone on that network can then read every device of this building and control it: stop the ventilation, change setpoints and acknowledge alarms. There is no password, except over OPC UA, and you are not asked again when someone connects.',
    ),
    html(
      'p',
      { class: 'note' },
      'Use it only on a network where you trust everyone, and never on one with the equipment of a real building.',
    ),
    cards,
    problem,
    html(
      'p',
      { class: 'muted' },
      'It lasts until you close the building, and is not saved with it.',
    ),
    html('p', { class: 'muted' }, systemQuestion(window.buildingSimulator.platform)),
    html('div', { class: 'buttons' }, refuse, allow),
  )

  const showProblem = (text: string) => {
    setText(problem, text)
    problem.hidden = text === ''
  }

  async function ask(): Promise<void> {
    const outcome = await store.commands.send({ type: 'list-network-interfaces' })
    const found = outcome.accepted ? (outcome.interfaces ?? []) : []
    list.replaceChildren(...found.map((it, index) => createCard(it, index === 0)))
    cards.hidden = found.length === 0
    allow.disabled = found.length === 0
    if (!outcome.accepted) showProblem(`Your networks were not found: ${outcome.reason}.`)
    else showProblem(found.length > 0 ? '' : 'This computer is on no network now.')
    if (!dialog.open) dialog.showModal()
    refuse.focus()
  }

  refuse.addEventListener('click', () => {
    dialog.close()
  })
  allow.addEventListener('click', () => {
    const address = list.querySelector<HTMLInputElement>('input:checked')?.value
    if (address === undefined) return
    allow.disabled = true
    void store.commands.send({ type: 'open-network', address }).then((outcome) => {
      allow.disabled = false
      if (!outcome.accepted) {
        showProblem(`Nothing was opened: ${outcome.reason}.`)
        return
      }
      dialog.close()
      say(`Others can now connect at ${address}. Network shows the full address of each device.`)
    })
  })
  // Without the building, there is nothing to open.
  store.subscribe(() => {
    if (dialog.open && store.status !== 'running') dialog.close()
  })
  return { dialog, ask }
}

function createCard(card: NetworkInterface, isChosen: boolean): HTMLElement {
  const input = html('input', { type: 'radio', name: 'network-card', value: card.address })
  input.checked = isChosen
  const note = hasNoNetwork(card) ? [html('small', {}, 'Not connected to a network')] : []
  return html(
    'label',
    {},
    input,
    html('span', {}, card.name, ...note),
    ' ',
    html('code', {}, card.address),
  )
}

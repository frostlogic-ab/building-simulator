import type { AddressList, Command, Project } from '../../../shared/bms-api'
import { html, setText } from '../dom'
import { createQuestion } from './certificate'
import { foundInWords } from './found'
import type { Context, Screen } from './screen'

/**
 * Searches the BACnet network for devices, or asks one OPC UA server what it has, and adds what the
 * user chooses to the BMS.
 */
export function createSearch({ feed, addDevices }: Context): Screen {
  const button = html('button', { type: 'button' }, 'Search for devices')
  const address = html('input', {
    type: 'text',
    'aria-label': 'Address of the OPC UA server',
    placeholder: '127.0.0.1:4840',
    spellcheck: 'false',
    required: '',
  })
  const browse = html('button', { type: 'submit' }, 'Browse')
  const server = html('form', { class: 'server', 'aria-label': 'OPC UA server' }, address, browse)
  // The same server can say what it has when the user trusts it.
  const question = createQuestion(feed, () => {
    busyWith(browseServer())
  })
  const outcome = html('p', { class: 'muted', role: 'status' })
  const rows = html('div')
  const add = html('button', { type: 'submit', class: 'main-action' }, 'Add to the BMS')
  const form = html('form', { 'aria-label': 'Devices that were found' }, rows, add)
  form.hidden = true
  let isBusy = false
  let choices: { readonly list: AddressList; readonly input: HTMLInputElement }[] = []

  function enable(): void {
    const isRunning = feed.status === 'running'
    button.disabled = browse.disabled = isBusy || !isRunning
    add.disabled = isBusy || !isRunning || !choices.some(({ input }) => input.checked)
    for (const { input } of choices) input.disabled = isBusy
  }

  function show(found: readonly AddressList[], project: Project): void {
    const devices = foundInWords(found, project)
    const count = devices.filter(({ canAdd, note }) => canAdd && note === '').length
    setText(
      outcome,
      devices.length === 0
        ? 'No device answered.'
        : count === 0
          ? 'No new device.'
          : count === 1
            ? '1 new device.'
            : `${String(count)} new devices.`,
    )
    choices = []
    const made = devices.map(({ list, name, about, note, canAdd }) => {
      const input = html('input', { type: 'checkbox' })
      // Only what is new is chosen from the start, because the others work as they are.
      input.checked = canAdd && note === ''
      input.hidden = !canAdd
      if (canAdd) choices.push({ list, input })
      const text = html('span', {}, name, html('small', {}, note))
      return html('label', {}, input, text, html('code', {}, about))
    })
    rows.replaceChildren(...made)
    form.hidden = devices.length === 0
    add.hidden = choices.length === 0
  }

  async function ask(command: Command, meanwhile: string, failed: string): Promise<void> {
    form.hidden = true
    question.show(undefined)
    setText(outcome, meanwhile)
    const answer = await feed.send(command)
    if (!answer.accepted) setText(outcome, `${failed}: ${answer.reason}.`)
    else if (answer.untrusted) {
      setText(outcome, 'The BMS does not know this server yet.')
      question.show(answer.untrusted)
    } else if (feed.known) show(answer.found ?? [], feed.known.project)
  }

  const search = () =>
    ask({ type: 'find-devices' }, 'Asking everyone on the network…', 'The search failed')
  const browseServer = () =>
    ask(
      { type: 'browse-server', address: address.value },
      'Asking the server what it has…',
      'The server was not read',
    )

  function busyWith(work: Promise<void>): void {
    isBusy = true
    enable()
    void work.finally(() => {
      isBusy = false
      enable()
    })
  }
  button.addEventListener('click', () => {
    busyWith(search())
  })
  server.addEventListener('submit', (event) => {
    event.preventDefault()
    busyWith(browseServer())
  })
  form.addEventListener('change', enable)
  form.addEventListener('submit', (event) => {
    event.preventDefault()
    const chosen = choices.filter(({ input }) => input.checked).map(({ list }) => list)
    // The list of devices is made anew when the BMS has started with them.
    if (chosen.length > 0) busyWith(addDevices(chosen))
  })

  const element = html(
    'section',
    { class: 'search', 'aria-label': 'Find devices' },
    html(
      'div',
      { class: 'search-head' },
      html(
        'div',
        {},
        html('h3', {}, 'Find devices'),
        html('p', { class: 'muted' }, 'Asks who is on the BACnet network, and what each can do.'),
      ),
      button,
    ),
    html(
      'div',
      { class: 'search-head' },
      html(
        'div',
        {},
        html('h3', {}, 'Browse an OPC UA server'),
        html('p', { class: 'muted' }, 'Asks one address which points it has.'),
      ),
      server,
    ),
    outcome,
    question.element,
    form,
  )
  return {
    element,
    update: enable,
  }
}

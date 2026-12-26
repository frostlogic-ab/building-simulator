import type { AddressList, Project } from '../../../shared/bms-api'
import { html, setText } from '../dom'
import { foundInWords } from './found'
import type { Context, Screen } from './screen'

/** Searches the BACnet network for devices, and adds those that the user chooses to the BMS. */
export function createSearch({ feed, addDevices }: Context): Screen {
  const button = html('button', { type: 'button' }, 'Search for devices')
  const outcome = html('p', { class: 'muted', role: 'status' })
  const rows = html('div')
  const add = html('button', { type: 'submit', class: 'main-action' }, 'Add to the BMS')
  const form = html('form', { 'aria-label': 'Devices that were found' }, rows, add)
  form.hidden = true
  let isBusy = false
  let choices: { readonly list: AddressList; readonly input: HTMLInputElement }[] = []

  function enable(): void {
    const isRunning = feed.status === 'running'
    button.disabled = isBusy || !isRunning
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

  async function search(): Promise<void> {
    form.hidden = true
    setText(outcome, 'Asking everyone on the network…')
    const answer = await feed.send({ type: 'find-devices' })
    if (!answer.accepted) setText(outcome, `The search failed: ${answer.reason}.`)
    else if (feed.known) show(answer.found ?? [], feed.known.project)
  }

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
    outcome,
    form,
  )
  return {
    element,
    update: enable,
  }
}

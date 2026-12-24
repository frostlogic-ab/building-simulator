import type { Launch } from '../../shared/api'
import type { Store } from '../state/store'
import { html, setText } from './dom'
import { commandOf, equipmentName, visibly } from './programs'

/** A program that a person must decide about. */
interface Question {
  readonly equipment: string
  readonly name: string
  readonly launch: Launch
}

/**
 * Asks before a program of someone's equipment starts for the first time, and again when it has
 * changed. `allow` lets the program with this fingerprint start. The core starts none without it.
 */
export function createPermission(
  store: Store,
  allow: (equipment: string, fingerprint: string) => void,
): HTMLElement {
  const title = html('h2', { id: 'permission-title' })
  const changed = html(
    'p',
    { class: 'note' },
    'You have allowed this program before, but it has changed since.',
  )
  const path = html('code')
  const command = html('code')
  const folder = html('code')
  const folderRow = html('div', {}, html('dt', {}, 'Runs in'), html('dd', {}, folder))
  // The one that does nothing has the focus, so that a key pressed too early starts no program.
  const refuse = html(
    'button',
    { type: 'button', class: 'side-action', autofocus: '' },
    'Don’t start',
  )
  const start = html('button', { type: 'button', class: 'main-action' }, 'Start program')
  const dialog = html(
    'dialog',
    { class: 'permission', 'aria-labelledby': 'permission-title' },
    title,
    changed,
    html(
      'p',
      {},
      'This equipment comes with a program that runs on your computer. It can do everything there that you can, so start it only if you trust where it comes from.',
    ),
    html(
      'dl',
      {},
      html('div', {}, html('dt', {}, 'Program'), html('dd', {}, path)),
      html('div', {}, html('dt', {}, 'Command'), html('dd', {}, command)),
      folderRow,
    ),
    html(
      'p',
      { class: 'muted' },
      'Your answer is remembered. You are asked again if the command or a file of the program changes.',
    ),
    html('div', { class: 'buttons' }, refuse, start),
  )

  let shown: Question | undefined

  function decide(decision: (question: Question) => void): void {
    if (!shown || start.disabled) return
    // The question closes when the core has heard it.
    start.disabled = true
    refuse.disabled = true
    decision(shown)
  }
  function doNotStart(): void {
    decide(({ equipment }) => void store.commands.send({ type: 'stop-program', equipment }))
  }
  start.addEventListener('click', () => {
    decide(({ equipment, launch }) => {
      allow(equipment, launch.fingerprint)
    })
  })
  refuse.addEventListener('click', doNotStart)
  // The Escape key.
  dialog.addEventListener('cancel', (event) => {
    event.preventDefault()
    doNotStart()
  })

  store.subscribe(() => {
    const question = questionIn(store)
    if (
      question?.equipment === shown?.equipment &&
      question?.launch.fingerprint === shown?.launch.fingerprint
    )
      return
    shown = question
    if (!question) {
      dialog.close()
      return
    }
    const { name, launch } = question
    setText(title, `Start the program of ${name}?`)
    changed.hidden = !launch.has_changed
    setText(path, visibly(launch.path))
    setText(command, commandOf(launch))
    setText(folder, visibly(launch.folder ?? ''))
    folderRow.hidden = !launch.folder
    start.disabled = false
    refuse.disabled = false
    if (!dialog.open) dialog.showModal()
    refuse.focus()
  })
  return dialog
}

/** One at a time, in the order of the core. */
function questionIn({ status, building }: Store): Question | undefined {
  if (status !== 'running' || !building) return undefined
  for (const { equipment, state, launch } of building.programs) {
    if (state !== 'needs-permission' || !launch) continue
    return { equipment, name: equipmentName(building, equipment), launch }
  }
  return undefined
}

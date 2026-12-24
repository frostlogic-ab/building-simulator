import type { Store } from '../state/store'
import { html } from './dom'

/**
 * Lists what did not match when a saved moment was opened, because the building has changed since.
 * It stays until the user closes it.
 */
export function createDifferences(store: Store): HTMLElement {
  const list = html('ul')
  const close = html('button', { type: 'button', class: 'main-action' }, 'OK')
  const note = html(
    'section',
    { class: 'differences', 'aria-labelledby': 'differences-title', hidden: '' },
    html('h2', { id: 'differences-title' }, 'The building has changed since this moment was saved'),
    list,
    html('p', {}, 'Everything else goes on from the moment.'),
    close,
  )
  close.addEventListener('click', () => {
    note.hidden = true
  })

  /** The list is the same one for as long as the core runs. */
  let shown: readonly string[] | null | undefined
  store.subscribe(() => {
    const differences = store.building?.model.differences
    if (differences === shown) return
    shown = differences
    list.replaceChildren(...(differences ?? []).map((it) => html('li', {}, it)))
    note.hidden = !differences?.length
  })
  return note
}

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
  let isClosed = false
  close.addEventListener('click', () => {
    isClosed = true
    note.hidden = true
  })

  /** The list is the same one for as long as the core runs. */
  let shown: readonly string[] | null | undefined
  store.subscribe(() => {
    // A recording that is played says nothing of it, and must not bring it back.
    const differences = store.live?.model.differences
    if (differences !== shown) {
      shown = differences
      isClosed = false
      list.replaceChildren(...(differences ?? []).map((it) => html('li', {}, it)))
    }
    note.hidden = isClosed || !differences?.length || store.status === 'replay'
  })
  return note
}

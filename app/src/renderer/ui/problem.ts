import type { Status, Store } from '../state/store'
import { html, setText } from './dom'

const PROBLEMS: Partial<Record<Status, string>> = {
  stopped: 'The building has stopped unexpectedly.',
  failed: 'The building could not start.',
}

/** Says that the building does not run, and lets the user start it again. */
export function createProblem(store: Store, restart: () => void): HTMLElement {
  const explanation = html('p')
  const again = html('button', { type: 'button', class: 'main-action' }, 'Start again')
  again.addEventListener('click', restart)
  const note = html('p', { class: 'muted' }, 'The building then begins from its start.')

  // It is always there, because a screen reader only tells what changes inside an alert.
  const problem = html('div', { class: 'problem', role: 'alert' })
  store.subscribe(() => {
    const text = PROBLEMS[store.status]
    if (!text) {
      problem.replaceChildren()
      return
    }
    setText(explanation, text)
    if (!problem.hasChildNodes()) problem.replaceChildren(explanation, again, note)
  })
  return problem
}

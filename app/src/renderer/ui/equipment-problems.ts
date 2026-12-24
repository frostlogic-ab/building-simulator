import type { EquipmentProblem } from '../../shared/api'
import type { Store } from '../state/store'
import { html } from './dom'
import './equipment-problems.css'

/** More than this would hide the building. The rest is shown when these are corrected. */
const MOST = 4

/** What the user reads above the list. */
export function problemsTitle(count: number): string {
  return count === 1
    ? 'Your own equipment has a mistake'
    : `Your own equipment has ${String(count)} mistakes`
}

/**
 * The mistakes in the files of the user's own equipment: which file, which field in it, and what can
 * be there. The core reads the files again when they change, so a mistake is gone from here as soon as
 * it is corrected.
 */
export function createEquipmentProblems(store: Store): HTMLElement {
  // It is always there, because a screen reader only tells what changes inside a status.
  const element = html('div', { class: 'equipment-problems', role: 'status' })
  let shown = ''
  store.subscribe(() => {
    const { building, status } = store
    const problems = (status === 'running' && building?.equipment_problems) || []
    // It comes anew with every state, 20 times a second.
    const now = JSON.stringify(problems)
    if (now === shown) return
    shown = now
    element.replaceChildren(...(problems.length > 0 ? contentFor(problems) : []))
  })
  return element
}

function contentFor(problems: readonly EquipmentProblem[]): Node[] {
  const items = problems.slice(0, MOST).map(problemItem)
  const left = problems.length - items.length
  const note = 'This goes away when you save the corrected file.'
  return [
    html('h2', {}, problemsTitle(problems.length)),
    html('ul', {}, ...items),
    html('p', {}, left > 0 ? `And ${String(left)} more. ${note}` : note),
  ]
}

/** One mistake in a list: the file, the field in it, and what can be there. */
export function problemItem({ file, field, message }: EquipmentProblem): HTMLLIElement {
  return html(
    'li',
    {},
    html('b', {}, file),
    ...(field ? [html('code', {}, field)] : []),
    html('span', {}, message),
  )
}

/** A list of mistakes that is a part of a panel. It is hidden when there are none. */
export function createMistakes(title: string): {
  element: HTMLElement
  update: (problems: readonly EquipmentProblem[]) => void
} {
  const list = html('ul')
  const element = html('section', { class: 'mistakes' }, html('h3', {}, title), list)
  element.hidden = true
  let shown = '[]'
  return {
    element,
    update: (problems) => {
      const now = JSON.stringify(problems)
      if (now === shown) return
      shown = now
      element.hidden = problems.length === 0
      list.replaceChildren(...problems.map(problemItem))
    },
  }
}

import { html } from './dom'
import type { View } from './view'

/** The place of the BMS screens. */
export function createBmsScreen(view: View): HTMLElement {
  const screen = html(
    'section',
    { id: 'bms', 'aria-label': 'Building management system' },
    html('h2', {}, 'Building management system'),
    html('p', { class: 'muted' }, 'The screens of the BMS are not in the app yet.'),
  )
  const show = () => {
    screen.hidden = view.screen !== 'bms'
  }
  view.subscribe(show)
  show()
  return screen
}

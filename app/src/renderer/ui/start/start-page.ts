import type { BuildingsApi } from '../../../shared/start-api'
import { html } from '../dom'
import { createMark } from '../top-bar'
import { createChoice } from './choice'

/** What the user sees when no building is open. */
export function createStartPage(buildings: BuildingsApi): HTMLElement[] {
  const choice = createChoice(buildings)
  void choice.show()
  return [
    html(
      'header',
      { id: 'top' },
      html('div', { class: 'brand' }, createMark(), html('h1', {}, 'Building Simulator')),
    ),
    html('main', { id: 'start' }, choice.element),
  ]
}

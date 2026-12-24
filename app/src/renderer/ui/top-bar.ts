import type { Store } from '../state/store'
import { html, icon, setPressed, setText, svg } from './dom'
import type { View } from './view'

const UNDO = 'M5 4 2 7l3 3M2 7h7a4 4 0 0 1 0 8H7'
const PLUS = 'M8 3v10M3 8h10'
const HOUSE = 'M3 9h18v12H3zM3 15h18M12 9v12M8 9V4h8v5'

/** The name of the building, which screen to show, and what to do with the building. */
export function createTopBar(store: Store, view: View): HTMLElement {
  const name = html('span', { class: 'building-name' })
  const mark = svg(
    'svg',
    { class: 'mark', viewBox: '0 0 24 24', 'aria-hidden': 'true' },
    svg('path', { d: HOUSE }),
  )

  const building = html('button', { type: 'button' }, 'Building')
  const bms = html(
    'button',
    { type: 'button' },
    html('abbr', { title: 'Building management system' }, 'BMS'),
  )
  building.addEventListener('click', () => {
    view.screen = 'building'
  })
  bms.addEventListener('click', () => {
    view.screen = 'bms'
  })

  // Both wait for their own part of the app.
  const undo = html(
    'button',
    { type: 'button', disabled: '', 'aria-label': 'Undo' },
    icon(UNDO),
    html('span', {}, 'Undo'),
  )
  const add = html(
    'button',
    { type: 'button', disabled: '', 'aria-label': 'Add equipment' },
    icon(PLUS),
    html('span', {}, 'Add equipment'),
  )

  store.subscribe(() => {
    setText(name, store.building?.model.name ?? '')
    name.title = name.textContent
  })
  const showScreen = () => {
    setPressed(building, view.screen === 'building')
    setPressed(bms, view.screen === 'bms')
  }
  view.subscribe(showScreen)
  showScreen()

  return html(
    'header',
    { id: 'top' },
    html('div', { class: 'brand' }, mark, html('h1', {}, 'Building Simulator'), name),
    html('div', { class: 'choice', role: 'group', 'aria-label': 'Screen' }, building, bms),
    html('div', { class: 'actions' }, undo, add),
  )
}

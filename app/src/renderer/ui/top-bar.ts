import type { BuildingSummary } from '../../shared/start-api'
import type { Store } from '../state/store'
import type { BmsFeed } from './bms/feed'
import { html, icon, setPressed, setText, svg } from './dom'
import type { View } from './view'

const UNDO = 'M5 4 2 7l3 3M2 7h7a4 4 0 0 1 0 8H7'
const PLUS = 'M8 3v10M3 8h10'
const MARK = 'M3 9h18v12H3zM3 15h18M12 9v12M8 9V4h8v5'
const DOWN = 'm4 6.2 4 4 4-4'

const HAS_OWN_UNDO =
  'input:not([type="range"], [type="checkbox"], [type="radio"]), textarea, [contenteditable], dialog'

/** The button that opens the library of equipment. */
export const createAddButton = (): HTMLButtonElement =>
  html(
    'button',
    { type: 'button', disabled: '', 'aria-label': 'Add equipment' },
    icon(PLUS),
    html('span', {}, 'Add equipment'),
  )

/** The sign of the app. */
export const createMark = (): SVGSVGElement =>
  svg(
    'svg',
    { class: 'mark', viewBox: '0 0 24 24', 'aria-hidden': 'true' },
    svg('path', { d: MARK }),
  )

/**
 * The name of the building, which screen to show, and what to do with the building. `takeBack` undoes
 * the last change, `add` is the button that opens the library, and `film` the one that opens the film
 * view. `choose` opens the list of buildings. It gets the name and the place of this one, which is
 * `opened`.
 */
export function createTopBar(
  store: Store,
  view: View,
  feed: BmsFeed,
  takeBack: () => void,
  add: HTMLButtonElement,
  film: HTMLButtonElement,
  choose: HTMLButtonElement,
  opened: BuildingSummary,
): HTMLElement {
  const name = html('span', { class: 'building-name' })
  choose.className = 'choose-building'
  choose.append(name, icon(DOWN))
  const unsaved = html(
    'span',
    { class: 'unsaved', title: 'The building has changes that are not saved', hidden: '' },
    'Not saved',
  )

  const number = html('span')
  const what = html('span', { class: 'visually-hidden' })
  const alarms = html('em', { class: 'count' }, number, what)
  const building = html('button', { type: 'button' }, 'Building')
  const bms = html(
    'button',
    { type: 'button' },
    html('abbr', { title: 'Building management system' }, 'BMS'),
  )
  const showAlarms = () => {
    const count = feed.openAlarms
    if (count === 0) {
      alarms.remove()
      return
    }
    setText(number, String(count))
    setText(what, count === 1 ? ' open alarm' : ' open alarms')
    if (!alarms.isConnected) bms.append(alarms)
  }
  feed.subscribe(showAlarms)
  building.addEventListener('click', () => {
    view.screen = 'building'
  })
  bms.addEventListener('click', () => {
    view.screen = 'bms'
  })

  const undo = html(
    'button',
    { type: 'button', disabled: '', 'aria-label': 'Undo' },
    icon(UNDO),
    html('span', {}, 'Undo'),
  )
  undo.title = 'Undo (Ctrl+Z or ⌘Z)'
  undo.addEventListener('click', takeBack)
  addEventListener('keydown', (event) => {
    const { key, ctrlKey, metaKey, altKey, shiftKey, target } = event
    if (key.toLowerCase() !== 'z' || !(ctrlKey || metaKey) || altKey || shiftKey) return
    // Text has an undo of its own, and a question has to be answered first.
    if (target instanceof Element && target.closest(HAS_OWN_UNDO)) return
    event.preventDefault()
    if (!event.repeat && !undo.disabled) takeBack()
  })

  const openTo = html('span')
  const networkOpen = html(
    'button',
    { type: 'button', class: 'network-open', hidden: '' },
    html('i', { 'aria-hidden': 'true' }),
    openTo,
  )
  networkOpen.addEventListener('click', () => {
    // There it can be closed.
    view.screen = 'building'
    view.selected = null
  })

  const showName = () => {
    // Another building can also be chosen when this one could not start.
    const building = store.building?.model.name ?? opened.name
    // A recording does not say where its building stands.
    const place = store.status === 'replay' ? null : opened.place
    setText(name, place ? `${building}, ${place}` : building)
    choose.title = `${name.textContent}. Choose another building`
  }
  showName()
  store.subscribe(() => {
    const { openOn } = store
    networkOpen.hidden = openOn === undefined
    setText(openTo, openOn === undefined ? '' : 'Open to the network')
    networkOpen.title = `Anyone on the local network can connect to the devices at ${openOn ?? ''}`
    showName()
    unsaved.hidden = !store.building?.has_unsaved_changes
    undo.disabled = store.status !== 'running' || !store.building?.can_undo
    add.disabled = store.status !== 'running'
    // A recording has the building, but not what the BMS knew.
    const isReplay = store.status === 'replay'
    bms.disabled = isReplay
    bms.title = isReplay ? 'A recording does not have the screens of the BMS' : ''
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
    html(
      'div',
      { class: 'brand' },
      createMark(),
      html('h1', {}, 'Building Simulator'),
      choose,
      unsaved,
    ),
    html('div', { class: 'choice', role: 'group', 'aria-label': 'Screen' }, building, bms),
    html('div', { class: 'actions' }, networkOpen, undo, add, film),
  )
}

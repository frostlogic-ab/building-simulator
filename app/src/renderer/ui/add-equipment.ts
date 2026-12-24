import { LIBRARY, type LibraryItem, ownLibrary } from '../equipment/library'
import type { Store } from '../state/store'
import { html, icon, svg } from './dom'
import type { View } from './view'
import './add-equipment.css'

const CLOSE = 'M4 4l8 8M12 4l-8 8'

/** A drawing of each type, in a square of 32 by 32. From the 3D design. */
const DRAWINGS: Partial<Record<string, string>> = {
  'electric-heater': 'M4 9h24v13H4zM8 12v7M12 12v7M16 12v7M20 12v7M24 12v7M8 22v3M24 22v3',
  radiator: 'M4 8h24v14H4zM9 8v14M14 8v14M19 8v14M24 8v14M4 12H1M28 18h3',
  'weather-station': 'M16 29V9M10 29h12M7 9h18M7 9V5M25 9V5M4 5h6M22 5h6M12 14h8v6h-8z',
}
const BOX = 'M5 7h22v18H5zM5 12h22'

/**
 * The library: what can be placed in the building. `toggle` opens and closes it, and `button` is
 * what does that on the page.
 */
export function createAddEquipment(
  store: Store,
  view: View,
  button: HTMLButtonElement,
): { element: HTMLElement; toggle: () => void } {
  const close = html(
    'button',
    { type: 'button', class: 'close', 'aria-label': 'Close' },
    icon(CLOSE),
  )
  const itemFor = ({ id, name, summary, obstacle }: LibraryItem): HTMLButtonElement => {
    const item = html(
      'button',
      { type: 'button' },
      svg(
        'svg',
        { viewBox: '0 0 32 32', 'aria-hidden': 'true' },
        svg('path', { d: DRAWINGS[id] ?? BOX }),
      ),
      html('span', {}, html('b', {}, name), ' ', html('small', {}, obstacle || summary)),
    )
    item.disabled = obstacle !== ''
    item.addEventListener('click', () => {
      show(false)
      view.placing = { type: id }
    })
    return item
  }
  const items = LIBRARY.map(itemFor)
  const own = html('div', { class: 'items', role: 'group', 'aria-labelledby': 'add-own' })
  const ownTitle = html('h3', { id: 'add-own' }, 'Your own')
  let shown: Partial<Record<string, string>> | undefined
  const showOwn = () => {
    const model = store.building?.model
    const types = model?.own_equipment_types
    // The core sends another one only after a change.
    if (types === shown && own.hidden === !own.hasChildNodes()) return
    shown = types
    const made = model ? ownLibrary(model).map(itemFor) : []
    own.replaceChildren(...made)
    own.hidden = ownTitle.hidden = made.length === 0
  }
  showOwn()
  store.subscribe(showOwn)
  const element = html(
    'section',
    { id: 'add', 'aria-label': 'Add equipment' },
    html(
      'div',
      { class: 'title' },
      html(
        'div',
        {},
        html('h2', {}, 'Add equipment'),
        html('p', {}, 'Pick one, then click a floor.'),
      ),
      close,
    ),
    html('div', { class: 'items' }, ...items),
    ownTitle,
    own,
  )

  function show(isOpen: boolean): void {
    element.hidden = !isOpen
    button.setAttribute('aria-expanded', String(isOpen))
  }
  show(false)
  button.setAttribute('aria-controls', element.id)

  function closeWithFocus(): void {
    const hadFocus = element.contains(document.activeElement)
    show(false)
    if (hadFocus) button.focus()
  }
  close.addEventListener('click', closeWithFocus)
  addEventListener(
    'keydown',
    (event) => {
      if (event.key !== 'Escape' || element.hidden) return
      // It only closes this, and not what is selected behind it.
      event.preventDefault()
      closeWithFocus()
    },
    { capture: true },
  )
  // A click on anything else is not about the library.
  addEventListener('pointerdown', ({ target }) => {
    if (element.hidden || !(target instanceof Node)) return
    if (!element.contains(target) && !button.contains(target)) show(false)
  })

  return {
    element,
    toggle: () => {
      const isOpen = element.hidden === true
      if (isOpen) view.placing = null
      if (isOpen) view.screen = 'building'
      show(isOpen)
      if (isOpen) items.find((it) => !it.disabled)?.focus()
    },
  }
}

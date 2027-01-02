import { inGroups, LIBRARY, type LibraryItem, ownLibrary } from '../equipment/library'
import type { Store } from '../state/store'
import { listed } from './details/words'
import { html, icon, svg } from './dom'
import { createMistakes } from './equipment-problems'
import type { View } from './view'
import './add-equipment.css'

const CLOSE = 'M4 4l8 8M12 4l-8 8'

/** A drawing of each type, in a square of 32 by 32. From the 3D design. */
const DRAWINGS: Partial<Record<string, string>> = {
  'borehole-field': 'M3 7h26M7 7v21M12 7v21M7 28h5M20 7v21M25 7v21M20 28h5',
  'ceiling-panel': 'M3 4h26M8 4v6M24 4v6M3 10h26v4H3zM9 18v5M16 18v8M23 18v5',
  'chilled-beam':
    'M3 5h26v5H3zM7 10v3M12 10v3M17 10v3M22 10v3M10 17c-3 2-5 4-5 8M22 17c3 2 5 4 5 8',
  'ceiling-cooler':
    'M4 5h24v12H4zM10 11m-3 0a3 3 0 1 0 6 0a3 3 0 1 0-6 0M22 11m-3 0a3 3 0 1 0 6 0a3 3 0 1 0-6 0M10 21v5M16 21v5M22 21v5',
  'chilled-cabinet': 'M5 3h22v26H5zM5 7h22M12.3 7v19M19.6 7v19M5 26h22M7 13h18M7 19h18',
  'cloth-duct': 'M3 11h26M3 21h26M3 11c-2 3-2 7 0 10M29 11c2 3 2 7 0 10M9 24v4M16 24v4M23 24v4',
  'co2-plant':
    'M3 5h26v22H3zM9 11m-3 0a3 3 0 1 0 6 0a3 3 0 1 0-6 0M16 11m-3 0a3 3 0 1 0 6 0a3 3 0 1 0-6 0M23 11m-3 0a3 3 0 1 0 6 0a3 3 0 1 0-6 0M7 18h18v5H7z',
  'deli-counter': 'M4 17h24v11H4zM6 17c0-6 4-9 10-9h10v9M10 21h12',
  'electric-heater': 'M4 9h24v13H4zM8 12v7M12 12v7M16 12v7M20 12v7M24 12v7M8 22v3M24 22v3',
  entrance: 'M5 4h22v5H5zM7 9v20M25 9v20M16 12v17M10 12v4M13 12v4M19 12v4M22 12v4',
  'freezer-island': 'M3 14h26v13H3zM3 14l4-4h18l4 4M11 14l1-4M21 14l-1-4',
  'plug-in-cabinet': 'M9 3h14v26H9zM9 23h14M9 7h14M12 11h8M12 15h8M12 19h8M12 26h8',
  radiator: 'M4 8h24v14H4zM9 8v14M14 8v14M19 8v14M24 8v14M4 12H1M28 18h3',
  'room-cooler': 'M9 3h14v26H9zM12 7h8M12 10h8M12 13h8M12 21h8v5h-8z',
  'server-rack': 'M8 3h16v26H8zM11 7h10M11 11h10M11 15h10M11 19h10M11 23h10',
  'tall-freezer': 'M5 3h22v26H5zM5 7h22M16 7v19M5 26h22M13 13v6M19 13v6',
  'weather-station': 'M16 29V9M10 29h12M7 9h18M7 9V5M25 9V5M4 5h6M22 5h6M12 14h8v6h-8z',
}
const BOX = 'M5 7h22v18H5zM5 12h22'
const OWN = 'M6 7h20v18H6zM11 13l-3 3 3 3M21 13l3 3-3 3M17.5 12l-3 8'

/** How long the core may take to find an example that was copied, in milliseconds. */
const TIME_TO_FIND = 5000

/** Equipment with a program that comes with the app. */
export interface Examples {
  /** The text of the `equipment.json` of each, by the id of the type. */
  all: () => Promise<Readonly<Record<string, string>>>
  /** Copies one to the user's own equipment. Gives whether it is there now. */
  copy: (id: string) => Promise<boolean>
}

/**
 * The library: what can be placed in the building. `toggle` opens and closes it, and `button` is
 * what does that on the page. `examples` are copied to the user's own equipment when they are chosen.
 */
export function createAddEquipment(
  store: Store,
  view: View,
  button: HTMLButtonElement,
  examples: Examples,
): { element: HTMLElement; toggle: () => void } {
  const close = html(
    'button',
    { type: 'button', class: 'close', 'aria-label': 'Close' },
    icon(CLOSE),
  )
  const place = (type: string, version?: string): void => {
    show(false)
    view.placing = { type, ...(version !== undefined && { version }) }
  }
  const itemFor = (
    { id, name, version, summary, needs, obstacle }: LibraryItem,
    drawing = DRAWINGS[id] ?? BOX,
    choose = place,
  ): HTMLButtonElement => {
    const more = obstacle || needsInWords(needs)
    const item = html(
      'button',
      { type: 'button' },
      svg('svg', { viewBox: '0 0 32 32', 'aria-hidden': 'true' }, svg('path', { d: drawing })),
      html(
        'span',
        {},
        html('b', {}, name),
        ' ',
        html('small', {}, summary),
        ...(more ? [' ', html('small', {}, more)] : []),
      ),
    )
    item.disabled = obstacle !== ''
    item.addEventListener('click', () => {
      choose(id, version?.id)
    })
    return item
  }
  const groups = inGroups(LIBRARY).map(({ name, items }, index) => {
    const title = html('h3', { id: `add-group-${String(index)}` }, name)
    const buttons = items.map((it) => itemFor(it))
    const list = html(
      'div',
      { class: 'items', role: 'group', 'aria-labelledby': title.id },
      ...buttons,
    )
    return { elements: [title, list], buttons }
  })
  const items = groups.flatMap(({ buttons }) => buttons)

  const own = html('div', { class: 'items own', role: 'group', 'aria-labelledby': 'add-own' })
  const ownTitle = html('h3', { id: 'add-own' }, 'Your own software')
  const ownNote = html(
    'p',
    {},
    'Your program runs by itself, in any language. It gets what the sensors measure, and answers what the equipment should do. An example is copied to your own equipment folder, where you can change it.',
  )
  const mistakes = createMistakes('Mistakes in your equipment folder')
  let texts: Readonly<Record<string, string>> = {}
  let shown: unknown[] = []
  const showOwn = () => {
    const model = store.building?.model
    const types = model?.own_equipment_types
    mistakes.update(store.building?.equipment_problems ?? [])
    // The core sends other types only after a change.
    const now = [types, texts, model !== undefined]
    if (now.every((it, index) => it === shown[index])) return
    shown = now
    const mine = model ? ownLibrary(model) : []
    const others = Object.fromEntries(
      Object.entries(texts).filter(([id]) => types?.[id] === undefined),
    )
    own.replaceChildren(
      ...mine.map((it) => itemFor(it, OWN)),
      ...ownLibrary({ own_equipment_types: others }).map((it) =>
        itemFor({ ...it, summary: `Example, ${it.summary}` }, OWN, (id) => void useExample(id)),
      ),
    )
  }
  /** Copies it, and goes on as soon as the core has found the copy. */
  async function useExample(id: string): Promise<void> {
    const buttons = [...own.querySelectorAll('button')]
    for (const it of buttons) it.disabled = true
    const isThere = (await examples.copy(id)) && (await untilFound(store, id))
    for (const it of buttons) it.disabled = false
    // The user may have closed the library in the meantime.
    if (isThere && !element.hidden) place(id)
  }
  showOwn()
  store.subscribe(showOwn)
  void examples.all().then((found) => {
    texts = found
    showOwn()
  })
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
    ...groups.flatMap(({ elements }) => elements),
    ownTitle,
    own,
    mistakes.element,
    ownNote,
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

/** For example "Connect to heating supply and heating return". Empty when it needs nothing. */
const needsInWords = (needs: readonly string[]): string =>
  needs.length > 0 ? `Connect to ${listed(needs)}` : ''

/** Waits until the building knows this type of the user's own. Gives whether it does. */
function untilFound(store: Store, type: string): Promise<boolean> {
  return new Promise((resolve) => {
    const check = () => {
      if (store.building?.model.own_equipment_types?.[type] !== undefined) end(true)
    }
    const stop = store.subscribe(check)
    const timer = setTimeout(() => {
      end(false)
    }, TIME_TO_FIND)
    function end(isFound: boolean): void {
      clearTimeout(timer)
      stop()
      resolve(isFound)
    }
    check()
  })
}

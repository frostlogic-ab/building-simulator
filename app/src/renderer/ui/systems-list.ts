import type { Store } from '../state/store'
import { html, setPressed, setText } from './dom'
import { createLegend } from './legend'
import { systemsOf, type System, type SystemId } from './systems'
import type { View } from './view'

interface Row {
  readonly button: HTMLButtonElement
  readonly value: HTMLElement
}

/** The systems of the building, each with one live value, and what the colours mean. */
export function createSystemsList(store: Store, view: View): HTMLElement {
  const list = html('div', { class: 'systems' })
  const rows = new Map<SystemId, Row>()

  function createRow({ id, name }: System): Row {
    const value = html('span', { class: 'value' })
    const button = html(
      'button',
      { type: 'button', class: `system-${id}` },
      html('i', { 'aria-hidden': 'true' }),
      html('span', {}, name),
      // Keeps the name and the value apart for those who listen.
      ' ',
      value,
    )
    button.addEventListener('click', () => {
      view.system = id
    })
    return { button, value }
  }

  function showChoice(): void {
    for (const [id, { button }] of rows) {
      setPressed(button, id === view.system && !view.selected)
    }
  }

  function showSystems(): void {
    if (!store.building) return
    const systems = systemsOf(store.building)
    // Equipment that is added or removed can bring a system or take one away.
    if (systems.map(({ id }) => id).join() !== [...rows.keys()].join()) {
      rows.clear()
      for (const system of systems) rows.set(system.id, createRow(system))
      list.replaceChildren(...[...rows.values()].map(({ button }) => button))
      if (!rows.has(view.system)) view.system = 'all'
      showChoice()
    }
    for (const { id, value } of systems) {
      const row = rows.get(id)
      if (row) setText(row.value, value)
    }
  }

  store.subscribe(showSystems)
  view.subscribe(showChoice)

  return html('nav', { id: 'left', 'aria-label': 'Systems' }, list, createLegend(view))
}

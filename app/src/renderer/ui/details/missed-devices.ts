import { html } from '../dom'
import type { Placement } from '../placement'
import { Rows, type Tab } from './rows'
import { codeOf } from './words'

/**
 * The devices that the BMS looks for although they are not in the building, for example after the user
 * has undone that one was placed. They stay here until the BMS is told, or they come back.
 */
export function createMissedDevices(placement: Placement): Tab {
  const element = html('section', { class: 'missed-by-bms', 'aria-label': 'Missed by the BMS' })
  const rows = new Rows(element, (id) => {
    const name = codeOf(id)
    const button = html('button', { type: 'button', class: 'main-action' }, 'Take it off the BMS')
    button.addEventListener('click', () => {
      button.disabled = true
      void placement.removeFromBms(id, name).finally(() => {
        button.disabled = false
      })
    })
    const text = `The BMS looks for ${name}, which is not in the building.`
    return { element: html('div', { class: 'note' }, html('p', {}, text), button) }
  })
  return {
    elements: [element],
    update: (building) => {
      const missed = placement.missedByBms(building).map((id) => ({ id }))
      element.hidden = missed.length === 0
      rows.update(missed, () => undefined)
    },
  }
}

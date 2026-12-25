import { typeOf } from '../../equipment/type'
import type { Building } from '../../state/building'
import { html } from '../dom'
import type { Placement } from '../placement'
import { createReplaceForm } from './replace-form'
import type { Tab } from './rows'

/**
 * Moves, replaces and removes a piece of equipment that came from the library, and tells the BMS about
 * it. `connections` says what it is connected to.
 */
export function createPlaceActions(
  id: string,
  placement: Placement,
  connections: Tab,
): { elements: readonly HTMLElement[]; update: (building: Building) => void } {
  const add = html('button', { type: 'button', class: 'main-action' }, 'Add to the BMS')
  const note = html(
    'section',
    { class: 'note unknown-to-bms', 'aria-label': 'BMS' },
    html('p', {}, 'The BMS does not know this device, so it cannot read it or write to it.'),
    add,
  )
  add.addEventListener('click', () => {
    add.disabled = true
    void placement.addToBms(id).finally(() => {
      add.disabled = false
    })
  })

  const move = html('button', { type: 'button', class: 'wide' }, 'Move')
  move.addEventListener('click', () => {
    placement.move(id)
  })
  const remove = html('button', { type: 'button', class: 'wide' }, 'Remove from the building')
  remove.addEventListener('click', () => {
    void placement.remove(id)
  })
  const form = createReplaceForm(id, placement)
  const place = html(
    'section',
    { class: 'place-actions', 'aria-label': 'Place' },
    move,
    form.button,
    remove,
    form.element,
  )

  return {
    elements: [...connections.elements, note, place],
    update: (building) => {
      const { model } = building
      connections.update(building)
      form.update(building)
      const { placeable = false, needs_room: needsRoom = false } = typeOf(model, id) ?? {}
      place.hidden = !placeable
      move.disabled = remove.disabled = form.button.disabled = placement.isOff
      // Only the floors of rooms can be chosen, so nothing else can be moved or replaced yet.
      move.hidden = form.button.hidden = !needsRoom
      note.hidden = placement.isKnownToBms(id) !== false
    },
  }
}

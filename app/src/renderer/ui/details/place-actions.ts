import { TYPES } from '../../equipment/type'
import type { Building } from '../../state/building'
import { html } from '../dom'
import type { Placement } from '../placement'

/** Moves and removes a piece of equipment that came from the library, and tells the BMS about it. */
export function createPlaceActions(
  id: string,
  placement: Placement,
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
  const place = html('section', { class: 'place-actions', 'aria-label': 'Place' }, move, remove)

  return {
    elements: [note, place],
    update: ({ model }) => {
      const type = model.equipment.find((it) => it.id === id)?.type
      const { placeable = false, needs_room: needsRoom = false } = TYPES[type ?? ''] ?? {}
      place.hidden = !placeable
      // Only the floors of rooms can be chosen, so nothing else can be moved yet.
      move.hidden = !needsRoom
      note.hidden = placement.isKnownToBms(id) !== false
    },
  }
}

import type { Equipment } from '../../../shared/api'
import { LIBRARY, type LibraryItem, oneOfEach, ownLibrary } from '../../equipment/library'
import type { Building } from '../../state/building'
import { html } from '../dom'
import type { Placement } from '../placement'
import { words } from './words'

/** One size that can be chosen, with its limits. */
export interface SizeField {
  readonly id: string
  readonly name: string
  readonly unit: string
  readonly min: number
  readonly max: number
  readonly value: number
}

/** The sizes of equipment of this type. They begin at those of `present` when it is of that type. */
export function sizeFields(
  { id: typeId, type }: LibraryItem,
  present: Pick<Equipment, 'type' | 'sizes'>,
): SizeField[] {
  const now = present.type === typeId ? present.sizes : undefined
  return type.sizes.flatMap(({ id, kind: { number } }) => {
    const value = now?.[id]?.value ?? type.defaults?.sizes?.[id]?.value
    if (!number || typeof value !== 'number') return []
    const { unit, min, max, states = [] } = number
    // A choice is a number too: "Front: 1 is doors, 2 is open".
    const choices = states.map((it, index) => `${String(index + 1)} is ${it}`).join(', ')
    const name = choices ? `${words(id)}: ${choices}` : words(id)
    return [{ id, name, unit: choices ? '' : unit, min, max, value }]
  })
}

/** Lets the user put another size or type in the place of a piece of equipment. */
export function createReplaceForm(
  id: string,
  placement: Placement,
): {
  /** Opens and closes the form. */
  button: HTMLButtonElement
  element: HTMLElement
  update: (building: Building) => void
} {
  const element = html('form', { id: 'replace-form', class: 'replace-form' })
  const button = html(
    'button',
    { type: 'button', class: 'wide', 'aria-expanded': 'false', 'aria-controls': element.id },
    'Replace',
  )
  const type = html('select')
  const sizes = html('div', { class: 'replace-form' })
  const put = html('button', { type: 'submit', class: 'main-action' }, 'Put it in place')
  element.append(html('label', {}, 'Type', type), sizes, put)
  let newest: Building | undefined
  let items: LibraryItem[] = []
  let inputs: { id: string; input: HTMLInputElement }[] = []

  const present = () => newest?.model.equipment.find((it) => it.id === id)

  function showSizes(): void {
    const item = items.find((it) => it.id === type.value)
    const equipment = present()
    const fields = item && equipment ? sizeFields(item, equipment) : []
    inputs = fields.map((it) => {
      const attributes = { type: 'number', step: 'any', required: '' }
      const limits = { min: String(it.min), max: String(it.max), value: String(it.value) }
      return { id: it.id, input: html('input', { ...attributes, ...limits }) }
    })
    sizes.replaceChildren(
      ...fields.map(({ name, unit }, index) =>
        html('label', {}, unit ? `${name}, ${unit}` : name, inputs[index]?.input ?? ''),
      ),
    )
  }

  function open(isOpen: boolean): void {
    element.hidden = !isOpen
    button.setAttribute('aria-expanded', String(isOpen))
    const equipment = present()
    if (!isOpen || !newest || !equipment) return
    // Only the floors of rooms can be chosen, so nothing else is in a room.
    items = oneOfEach([...LIBRARY, ...ownLibrary(newest.model)]).filter(
      ({ obstacle }) => obstacle === '',
    )
    type.replaceChildren(...items.map((it) => html('option', { value: it.id }, it.name)))
    type.value = equipment.type
    showSizes()
    type.focus()
  }
  open(false)

  type.addEventListener('change', showSizes)
  button.addEventListener('click', () => {
    open(element.hidden === true)
  })
  element.addEventListener('submit', (event) => {
    event.preventDefault()
    const chosen = Object.fromEntries(inputs.map((it) => [it.id, it.input.valueAsNumber]))
    put.disabled = true
    void placement
      .replace(id, type.value, chosen)
      .then((isDone) => {
        if (!isDone) return
        open(false)
        button.focus()
      })
      .finally(() => {
        put.disabled = false
      })
  })

  return {
    button,
    element,
    update: (building) => {
      newest = building
      if (placement.isOff && !element.hidden) open(false)
    },
  }
}

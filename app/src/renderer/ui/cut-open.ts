import { html, setPressed } from './dom'
import type { View } from './view'

/** The name of the choice that shows all of the building. */
const WHOLE = 'Roof'

/**
 * Lets the user cut the building open above a floor, and close its front. The floors are in the order
 * in which they lie above each other. With `isLocked`, the front stays as it is, because one system
 * is seen through the walls.
 */
export function createCutOpen(view: View): {
  element: HTMLElement
  update: (floors: readonly string[]) => void
  setLocked: (isLocked: boolean) => void
} {
  const list = html('div', { class: 'floors', role: 'group', 'aria-label': 'Show floors up to' })
  const front = html('input', { type: 'checkbox', role: 'switch', 'aria-label': 'Front wall' })
  front.addEventListener('change', () => {
    view.isFrontClosed = front.checked
  })
  const element = html(
    'section',
    { class: 'cut', 'aria-label': 'Cut open' },
    html('h2', {}, 'Cut open'),
    list,
    html(
      'label',
      { class: 'switch' },
      html('span', {}, 'Front wall'),
      front,
      html('i', { 'aria-hidden': 'true' }),
    ),
  )
  let rows: { button: HTMLButtonElement; floor: number | null }[] = []
  let shown = ''

  const showChoice = () => {
    const { topFloor } = view
    for (const { button, floor } of rows) {
      setPressed(button, floor === topFloor)
      const isIn = topFloor === null || (floor !== null && floor <= topFloor)
      button.classList.toggle('in', isIn)
    }
    front.checked = view.isFrontClosed
  }
  view.subscribe(showChoice)

  return {
    element,
    update: (floors) => {
      const key = JSON.stringify(floors)
      if (key === shown) return
      shown = key
      const choices = [
        ...floors.map((name, floor) => ({ name, floor })),
        { name: WHOLE, floor: null },
      ]
      rows = choices.toReversed().map(({ name, floor }) => {
        const button = html('button', { type: 'button' }, name)
        button.addEventListener('click', () => {
          view.topFloor = floor
        })
        return { button, floor }
      })
      list.replaceChildren(...rows.map(({ button }) => button))
      showChoice()
    },
    setLocked: (isLocked) => {
      front.disabled = isLocked
    },
  }
}

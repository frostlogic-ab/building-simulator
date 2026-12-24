import { html, setPressed } from './dom'
import { isSame, type Selection, type View } from './view'

/** Something to look at, with its name. */
export interface Choice extends Selection {
  readonly name: string
}

interface Row {
  readonly button: HTMLButtonElement
  readonly selection: Selection | null
}

/**
 * A list of the whole building, its rooms and its equipment, to choose from with the mouse or the
 * keyboard. `lookAt` also hears of a choice that was made already, to go back to it.
 */
export function createLookAt(
  view: View,
  lookAt: (selection: Selection | null) => void,
): { element: HTMLElement; update: (choices: readonly Choice[]) => void } {
  const legend = html('legend', {}, 'Look at')
  const element = html('fieldset', { class: 'look-at' }, legend)
  let rows: Row[] = []
  let shown = ''

  const showChoice = () => {
    for (const { button, selection } of rows) setPressed(button, isSame(selection, view.selected))
  }
  const createRow = (name: string, selection: Selection | null): Row => {
    const button = html('button', { type: 'button' }, name)
    button.addEventListener('click', () => {
      lookAt(selection)
    })
    return { button, selection }
  }
  view.subscribe(showChoice)

  return {
    element,
    update: (choices) => {
      const key = JSON.stringify(choices.map(({ kind, id, name }) => [kind, id, name]))
      if (key === shown) return
      shown = key
      rows = [
        createRow('Whole building', null),
        ...choices.map(({ kind, id, name }) => createRow(name, { kind, id })),
      ]
      element.replaceChildren(legend, ...rows.map(({ button }) => button))
      showChoice()
    },
  }
}

import type { Store } from '../state/store'
import type { Say } from './changes'
import { html, setPressed, setText } from './dom'
import { programsInWords, type ProgramInWords } from './programs'
import type { View } from './view'

/**
 * Your own programs that run equipment, one line each. A line goes to the program in the details.
 * `say` tells when one stops or does not answer.
 */
export function createProgramsList(store: Store, view: View, say: Say): HTMLElement {
  const rows = html('div')
  const element = html('section', { class: 'programs' }, html('h2', {}, 'Your programs'), rows)
  element.hidden = true
  const buttons = new Map<string, { button: HTMLButtonElement; status: HTMLElement }>()
  const lights = new Map<string, ProgramInWords['light']>()

  function createRow({ equipment, name }: ProgramInWords): HTMLButtonElement {
    const status = html('span', { class: 'value' })
    const button = html(
      'button',
      { type: 'button' },
      html('i', { 'aria-hidden': 'true' }),
      html('span', {}, name),
      ' ',
      status,
    )
    button.addEventListener('click', () => {
      view.showProgram(equipment)
    })
    buttons.set(equipment, { button, status })
    return button
  }

  const isSelected = (equipment: string): boolean =>
    view.selected?.kind === 'equipment' && view.selected.id === equipment

  function tellWhenBad({ equipment, name, light, status }: ProgramInWords): void {
    const before = lights.get(equipment)
    lights.set(equipment, light)
    // Whoever looks at it sees it, and has often done it.
    if (light !== 'bad' || before === 'bad' || isSelected(equipment)) return
    say(`The program of ${name} ${status === 'Stopped' ? 'has stopped' : 'does not answer'}.`, {
      name: 'Show the program',
      run: () => {
        view.showProgram(equipment)
      },
    })
  }

  function show(): void {
    const programs = store.building ? programsInWords(store.building) : []
    element.hidden = programs.length === 0
    if (programs.map((it) => it.equipment).join() !== [...buttons.keys()].join()) {
      buttons.clear()
      rows.replaceChildren(...programs.map(createRow))
    }
    for (const program of programs) {
      const row = buttons.get(program.equipment)
      if (!row) continue
      setText(row.status, program.status)
      row.button.dataset['light'] = program.light
      setPressed(row.button, isSelected(program.equipment))
      // In a recording it is long over, and nothing can be done about it.
      if (store.status !== 'replay') tellWhenBad(program)
    }
  }

  store.subscribe(show)
  view.subscribe(show)
  return element
}

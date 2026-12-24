import type { Command } from '../../shared/api'
import type { Store } from '../state/store'
import { html, icon, setPressed, setText } from './dom'
import { programsInWords, type ProgramInWords } from './programs'

const CLOSE = 'M4 4l8 8M12 4l-8 8'

/**
 * Your own programs that run equipment: `list` has one line for each, and `card` shows one of them
 * with what it prints. The card opens by itself when a program stops or does not answer.
 */
export function createPrograms(
  store: Store,
  refused: (reason: string) => void,
): { list: HTMLElement; card: HTMLElement } {
  const rows = html('div')
  const list = html('section', { class: 'programs' }, html('h2', {}, 'Your programs'), rows)
  list.hidden = true
  const buttons = new Map<string, { button: HTMLButtonElement; status: HTMLElement }>()

  const name = html('h2')
  const close = html('button', { type: 'button', 'aria-label': 'Close' }, icon(CLOSE))
  const status = html('b', { class: 'status' })
  const place = html('code')
  const note = html('p', { class: 'note' })
  const problem = html('p', { class: 'note' })
  const start = html('button', { type: 'button', class: 'main-action' })
  const stop = html('button', { type: 'button', class: 'side-action' }, 'Stop program')
  const outputTitle = html('h3', {}, 'Output')
  const output = html('pre', { tabindex: '0', 'aria-label': 'What the program prints' })
  const noOutput = html('p', { class: 'muted' }, 'It has not printed anything.')
  const card = html(
    'section',
    { id: 'program', 'aria-label': 'Program' },
    html('div', { class: 'title' }, name, close),
    // A screen reader tells when these change.
    html('div', { role: 'status' }, status, note, problem),
    html('p', { class: 'place' }, place),
    html('div', { class: 'buttons' }, start, stop),
    outputTitle,
    output,
    noOutput,
  )
  card.hidden = true

  let chosen: string | undefined
  let shownOutput: readonly string[] | undefined
  const lights = new Map<string, ProgramInWords['light']>()

  function choose(equipment: string | undefined): void {
    chosen = equipment
    shownOutput = undefined
    show()
  }

  function send(type: Extract<Command['type'], 'start-program' | 'stop-program'>): void {
    if (chosen === undefined) return
    void store.commands.send({ type, equipment: chosen }).then((outcome) => {
      if (!outcome.accepted) refused(outcome.reason)
    })
  }
  close.addEventListener('click', () => {
    choose(undefined)
  })
  start.addEventListener('click', () => {
    send('start-program')
  })
  stop.addEventListener('click', () => {
    send('stop-program')
  })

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
      choose(chosen === equipment ? undefined : equipment)
    })
    buttons.set(equipment, { button, status })
    return button
  }

  function showCard(program: ProgramInWords | undefined): void {
    card.hidden = !program
    if (!program) return
    const isRunning = store.status === 'running'
    setText(name, program.name)
    setText(status, program.status)
    status.dataset['light'] = program.light
    for (const [element, text] of [
      [note, program.note],
      [problem, program.problem],
    ] as const) {
      setText(element, text)
      element.hidden = !text
    }
    // A recording has neither its command nor what it printed.
    const isRecording = store.status === 'replay'
    setText(place, isRecording ? '' : program.place)
    setText(start, program.canStop ? 'Restart program' : 'Start program')
    start.hidden = !program.canStart
    stop.hidden = !program.canStop
    start.disabled = stop.disabled = !isRunning
    outputTitle.hidden = isRecording
    noOutput.hidden = isRecording || program.output.length > 0
    if (program.output === shownOutput) return
    // Whoever has scrolled up reads something there.
    const isAtEnd = output.scrollTop + output.clientHeight >= output.scrollHeight - 4
    shownOutput = program.output
    output.textContent = program.output.join('\n')
    output.hidden = program.output.length === 0
    if (isAtEnd) output.scrollTop = output.scrollHeight
  }

  function show(): void {
    const programs = store.building ? programsInWords(store.building) : []
    list.hidden = programs.length === 0
    if (programs.map((it) => it.equipment).join() !== [...buttons.keys()].join()) {
      buttons.clear()
      rows.replaceChildren(...programs.map(createRow))
    }
    for (const { equipment, status: text, light } of programs) {
      const row = buttons.get(equipment)
      if (!row) continue
      setText(row.status, text)
      row.button.dataset['light'] = light
      setPressed(row.button, equipment === chosen)
      // Only when it goes wrong, so that it can be closed.
      if (light === 'bad' && lights.get(equipment) !== 'bad') {
        lights.set(equipment, light)
        choose(equipment)
        return
      }
      lights.set(equipment, light)
    }
    showCard(programs.find((it) => it.equipment === chosen))
  }

  store.subscribe(show)
  return { list, card }
}

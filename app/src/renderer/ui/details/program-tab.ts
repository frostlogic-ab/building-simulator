import type { Command, LinkMessage, Timing } from '../../../shared/api'
import type { Building } from '../../state/building'
import type { Store } from '../../state/store'
import { html, setPressed, setText } from '../dom'
import { createMistakes } from '../equipment-problems'
import { programInWords, type ProgramInWords } from '../programs'
import { type Line, Rows, type Tab } from './rows'

const TIMINGS: readonly { timing: Timing; name: string; note: string }[] = [
  { timing: 'in-step', name: 'In step', note: 'The building waits for each answer.' },
  {
    timing: 'free-running',
    name: 'Free running',
    note: 'The building waits for nothing, as with real hardware.',
  },
]

/**
 * The program of your own that runs a piece of equipment: how it is, what it is told and answers, and
 * what it prints. `say` tells the user something in a sentence.
 */
export function createProgramTab(id: string, store: Store, say: (text: string) => void): Tab {
  const file = html('code')
  const mark = html('i', { 'aria-hidden': 'true' })
  const state = html('span')
  const folder = html('code')
  const place = html('code')
  const note = html('p', { class: 'note' })
  const problem = html('p', { class: 'note' })
  const mistakes = createMistakes('Mistakes in its equipment.json')

  const createButton = (
    name: string,
    failure: string,
    command: () => Command,
  ): HTMLButtonElement => {
    const button = html('button', { type: 'button' }, name)
    button.addEventListener('click', () => {
      void store.commands.send(command()).then((outcome) => {
        if (!outcome.accepted) say(`${failure}: ${outcome.reason}.`)
      })
    })
    return button
  }
  const start = createButton('', 'The program was not started', () => ({
    type: 'start-program',
    equipment: id,
  }))
  const stop = createButton('', 'The program was not stopped', () => ({
    type: 'stop-program',
    equipment: id,
  }))
  const wait = createButton('Wait for a debugger', 'Nothing waits for your program', () => ({
    type: 'wait-for-program',
    equipment: id,
  }))
  const timings = TIMINGS.map((it) => ({
    ...it,
    button: createButton(it.name, 'The timing was not changed', () => ({
      type: 'set-program-timing',
      equipment: id,
      timing: it.timing,
    })),
  }))
  const timingNote = html('p', { class: 'muted' })

  const lines = html('ol')
  const count = html('span', { class: 'muted' })
  const messages = new Rows(lines, createMessage)
  const noMessages = html('p', { class: 'muted' }, 'Nothing has been said yet.')
  const output = html('pre', { tabindex: '0', 'aria-label': 'What the program prints' })
  const noOutput = html('p', { class: 'muted' })
  let shownOutput: readonly string[] | undefined

  function showOutput(program: ProgramInWords): void {
    setText(
      noOutput,
      program.canWait ? 'It has not printed anything.' : 'You see it where you start the program.',
    )
    if (program.output === shownOutput) return
    // Whoever has scrolled up reads something there.
    const isAtEnd = output.scrollTop + output.clientHeight >= output.scrollHeight - 4
    shownOutput = program.output
    output.textContent = program.output.join('\n')
    output.hidden = program.output.length === 0
    noOutput.hidden = !output.hidden
    if (isAtEnd) output.scrollTop = output.scrollHeight
  }

  const said = html(
    'section',
    { class: 'messages' },
    html('h3', {}, 'Equipment link ', count),
    lines,
    noMessages,
  )
  const printed = html(
    'section',
    { class: 'output' },
    html('h3', {}, 'Output'),
    place,
    output,
    noOutput,
  )
  const elements = [
    html(
      'section',
      { class: 'program', 'aria-label': 'Program' },
      html(
        'div',
        { class: 'program-file' },
        file,
        // A screen reader tells when these change.
        html('p', { class: 'contact', role: 'status' }, mark, state),
      ),
      folder,
      html('div', { class: 'program-buttons' }, start, stop, wait),
      html(
        'div',
        { class: 'choice', role: 'group', 'aria-label': 'Timing' },
        ...timings.map(({ button }) => button),
      ),
      timingNote,
      note,
      problem,
      mistakes.element,
    ),
    said,
    printed,
  ]

  return {
    elements,
    isOf: (building) => building.programs.some(({ equipment }) => equipment === id),
    update: (building: Building) => {
      const isRecording = store.status === 'replay'
      const program = programInWords(building, id, isRecording)
      if (!program) return
      // A recording has neither what it said nor what it printed.
      said.hidden = printed.hidden = isRecording
      setText(file, program.file)
      mark.className = `state-mark ${program.light}`
      setText(state, program.state)
      for (const [element, text] of [
        [folder, program.folder],
        [place, program.place],
        [note, program.note],
        [problem, program.problem],
      ] as const) {
        setText(element, text)
        element.hidden = text === ''
      }
      const isRunning = store.status === 'running'
      setText(start, program.start)
      setText(stop, program.stop)
      start.disabled = !isRunning || !program.canStart
      stop.disabled = !isRunning || !program.canStop
      wait.disabled = !isRunning || !program.canWait
      for (const { timing, button, note } of timings) {
        button.disabled = !isRunning
        setPressed(button, timing === program.timing)
        if (timing === program.timing) setText(timingNote, note)
      }
      const type = building.model.equipment.find((it) => it.id === id)?.type
      const problems = building.equipment_problems ?? []
      mistakes.update(problems.filter((it) => it.file === `${type ?? ''}/equipment.json`))

      setText(count, `${program.messageCount} so far`)
      noMessages.hidden = program.messages.length > 0
      messages.update(
        program.messages.map((it, index) => ({ ...it, id: String(index) })),
        (line, message) => {
          line.update(message)
        },
      )
      showOutput(program)
    },
  }
}

function createMessage(): Line & { update: (message: LinkMessage) => void } {
  const [who, text] = [html('span'), html('code')]
  const element = html('li', {}, who, ' ', text)
  return {
    element,
    update: (message) => {
      const isSent = message.from === 'simulator'
      element.className = isSent ? 'sent' : 'answer'
      setText(who, isSent ? 'sent' : 'answer')
      setText(text, message.text)
    },
  }
}

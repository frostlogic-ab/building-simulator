import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import { copyExample, examplesIn } from '../../src/main/examples'
import {
  firstMoment,
  nextMoment,
  type Building,
  type StateMessage,
} from '../../src/renderer/state/building'
import { statusOf } from '../../src/renderer/ui/details/status'
import { commandOf, programInWords, programsInWords, quoted } from '../../src/renderer/ui/programs'
import { timeInWords } from '../../src/renderer/ui/time'
import { View } from '../../src/renderer/ui/view'
import type { Launch, LinkMessage, Program, ProgramState } from '../../src/shared/api'
import { readRecording } from '../fixtures/recording'

const recorded = readRecording().flatMap(({ received }) => (received ? [received] : []))
const model = recorded.find((it) => it.type === 'model')
const first = recorded.find((it) => it.type === 'state')
if (!model || !first) throw new Error('The recording has no building')

const HEATER = 'heater-1'
const HOLDER = `the program of ${HEATER}`

const launch: Launch = {
  path: 'C:\\Python\\python.exe',
  arguments: ['smart_heater.py'],
  folder: 'C:\\equipment\\smart-heater',
  fingerprint: '12ab',
  has_changed: false,
}

/** One that the simulator starts, as the core tells of it. */
const started = (state: ProgramState, changes: Partial<Program> = {}): Program => ({
  equipment: HEATER,
  port: 50123,
  state,
  timing: 'in-step',
  is_yours: false,
  file: 'smart_heater.py',
  folder: 'C:\\equipment\\smart-heater',
  launch,
  message_count: 0,
  ...changes,
})
const yours = (state: ProgramState, changes: Partial<Program> = {}): Program =>
  started(state, { is_yours: true, port: 7021, ...changes })

const withProgram = (program: Program, changes: Partial<StateMessage> = {}): Building =>
  firstMoment(model, {
    ...first,
    mode: { type: 'live' },
    true_speed: 1,
    programs: [program],
    ...changes,
  })
const words = (program: Program, changes: Partial<StateMessage> = {}) =>
  programInWords(withProgram(program, changes), HEATER)

describe('the state of a program', () => {
  it.each<[ProgramState, string, string]>([
    ['needs-permission', 'Not allowed to start', 'idle'],
    ['waiting-to-connect', 'Starting', 'idle'],
    ['in-step', 'Runs in step', 'good'],
    ['free-running', 'Free running', 'good'],
    ['waiting-for-answer', 'Waiting for your program', 'idle'],
    ['not-answering', 'Does not answer', 'bad'],
    ['gone', 'Stopped', 'bad'],
  ])('%s is "%s"', (state, text, light) => {
    expect(words(started(state))).toMatchObject({ file: 'smart_heater.py', state: text, light })
  })

  it('is the same in the tab, at the top of the panel and in the time bar while it waits', () => {
    const building = withProgram(started('waiting-for-answer'), { held_by: [HOLDER] })
    const waiting = 'Waiting for your program'
    expect(programInWords(building, HEATER)?.state).toBe(waiting)
    expect(statusOf(building, HEATER)).toEqual({ light: 'idle', text: waiting })
    expect(timeInWords(building).pace).toBe(waiting)
  })

  it('says why it does not run, and what that means', () => {
    const gone = words(started('gone', { ended: 'it ended (exit code: 1)' }))
    expect(gone?.note).toContain('it ended (exit code: 1). The equipment has a dead controller')
    expect(gone?.note).not.toContain('built')
    expect(words(started('in-step'))?.note).toBe('')
  })

  it('does not say what to do in a recording, which has no command', () => {
    const inRecording = (program: Program) => programInWords(withProgram(program), HEATER, true)
    const { launch: _, folder, ...recorded } = started('gone', { ended: 'you stopped it' })
    expect(inRecording(recorded)?.note).toContain('you stopped it. The equipment has a dead')
    expect(inRecording(recorded)?.note).not.toContain('built')
    expect(inRecording(yours('waiting-to-connect'))?.note).toBe('')
  })

  it('says what to do when there is nothing to start', () => {
    const { launch: _, ...unbuilt } = started('gone', { file: 'smart_heater' })
    const missing = words({
      ...unbuilt,
      ended: 'it could not be started: there is no such program',
    })
    expect(missing?.note).toContain('If it has to be built first')
    // It can be tried again once it is built.
    expect(missing).toMatchObject({ file: 'smart_heater', canStart: true, place: '' })
  })

  it('names the field that was wrong in an answer', () => {
    const problem = { field: 'actuators.heater', message: 'must be a number in %' }
    expect(words(started('in-step', { problem }))?.problem).toBe(
      'Its answer was wrong. actuators.heater: must be a number in %',
    )
  })

  it('is there for each program and for no other equipment', () => {
    const building = withProgram(started('in-step'))
    expect(programsInWords(building).map(({ equipment }) => equipment)).toEqual([HEATER])
    expect(programInWords(building, 'ahu-1')).toBeUndefined()
  })
})

describe('the buttons', () => {
  const buttons = (program: Program) => {
    const { start, canStart, stop, canStop, canWait } = words(program) ?? {}
    return [canStart && start, canStop && stop, canWait]
  }

  it('offer what is of use', () => {
    expect(buttons(started('in-step'))).toEqual(['Start again', 'Stop program', true])
    expect(buttons(started('not-answering'))).toEqual(['Start again', 'Stop program', true])
    expect(buttons(started('gone'))).toEqual(['Start program', false, true])
    expect(buttons(started('needs-permission'))).toEqual([false, false, true])
  })

  it('give a program back to the simulator', () => {
    expect(buttons(yours('waiting-to-connect'))).toEqual(['Start program', 'Stop waiting', false])
    expect(buttons(yours('in-step'))).toEqual(['Start program', 'Stop program', false])
    expect(buttons(yours('gone'))).toEqual(['Start program', false, true])
  })

  it('cannot start one without a command', () => {
    const { file, launch: _, ...program } = yours('gone')
    expect(file).toBeDefined()
    expect(words(program)).toMatchObject({ file: 'Your program', canStart: false })
  })
})

describe('a program that the user starts', () => {
  it('is told where to connect, and that the building waits', () => {
    const held = { held_by: [HOLDER] }
    const waiting = words(yours('waiting-to-connect'), held)
    expect(waiting).toMatchObject({
      status: 'Not connected',
      state: 'Waiting for your program',
      place: 'You start it yourself, on 127.0.0.1:7021',
    })
    expect(waiting?.note).toContain('connects to port 7021. The building stands still')
    expect(timeInWords(withProgram(yours('waiting-to-connect'), held)).pace).toBe(
      'Waiting for your program',
    )
    // Not one that runs freely.
    expect(words(yours('waiting-to-connect'))?.note).not.toContain('stands still')
  })

  it('is told how to use another port than the usual one', () => {
    expect(words(yours('waiting-to-connect', { port: 7024 }))?.note).toContain(
      'Set the environment variable BSIM_LINK_PORT to 7024.',
    )
  })
})

describe('the messages', () => {
  const message = (number: number): LinkMessage => ({
    from: number % 2 ? 'program' : 'simulator',
    text: String(number),
  })
  const many = (from: number, to: number) =>
    Array.from({ length: to - from }, (_, index) => message(from + index))

  it('are the last ones both ways, the newest first', () => {
    let building = withProgram(started('in-step', { new_messages: many(0, 3), message_count: 3 }))
    const next = (new_messages: LinkMessage[] | undefined, message_count: number) => {
      const program = started('in-step', { message_count, ...(new_messages && { new_messages }) })
      building = nextMoment(building, { ...first, programs: [program] })
      return programInWords(building, HEATER)
    }
    const before = building.programs[0]?.messages
    expect(next(undefined, 3)?.messages.map(({ text }) => text)).toEqual(['2', '1', '0'])
    // The panel sees by this that there is nothing to do.
    expect(building.programs[0]?.messages).toBe(before)

    const burst = next(many(3, 23), 12345)
    expect(burst?.messages).toHaveLength(20)
    expect(burst?.messages[0]).toEqual(message(22))
    expect(burst?.messageCount.replace(/\D/g, '')).toBe('12345')
  })
})

it('has a command that hides nothing', () => {
  const given = ['controller.mjs', '--name', 'my heater']
  const command = commandOf({ ...launch, path: '/usr/bin/node', arguments: given })
  expect(command).toBe('node controller.mjs --name "my heater"')
  // This sign turns the direction of the text around.
  expect(quoted('a\u202Eb')).toBe('a<U+202E>b')
  expect(quoted('one\ntwo')).toBe('one<U+000A>two')
  expect(quoted('')).toBe('""')
})

it('is asked for once, also when its equipment is selected already', () => {
  const view = new View()
  const told = vi.fn()
  view.subscribe(told)
  view.showProgram(HEATER)
  expect(view.selected).toEqual({ kind: 'equipment', id: HEATER })
  expect([view.takeProgramWish(), view.takeProgramWish()]).toEqual([true, false])
  view.showProgram(HEATER)
  expect(told).toHaveBeenCalledTimes(2)
  expect(view.takeProgramWish()).toBe(true)
})

describe('the examples', () => {
  const folder = join(import.meta.dirname, '../../../examples')

  it('can be placed as they are', () => {
    const texts = examplesIn(folder)
    expect(Object.keys(texts)).toEqual(['smart-heater-python', 'smart-heater-c'])
    const types = Object.values(texts).map((it) => JSON.parse(it) as Record<string, unknown>)
    expect(types).toEqual([
      expect.objectContaining({ name: 'Smart heater (Python)', placeable: true }),
      expect.objectContaining({ name: 'Smart heater (C)', placeable: true }),
    ])
  })

  it('are only those that are there', async () => {
    const empty = mkdtempSync(join(tmpdir(), 'bsim-no-examples-'))
    expect(examplesIn(empty)).toEqual({})
    expect(examplesIn(join(empty, 'missing'))).toEqual({})
    // Not a path that the page has made up.
    await expect(copyExample('no-program', folder, '../examples')).rejects.toThrow('no example')
    rmSync(empty, { recursive: true })
  })
})

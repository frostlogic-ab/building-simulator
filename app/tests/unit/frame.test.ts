import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { Outcome } from '../../src/renderer/state/commands'
import { firstMoment, type Building, type StateMessage } from '../../src/renderer/state/building'
import { History } from '../../src/renderer/state/history'
import { formatNumber } from '../../src/renderer/ui/format'
import { commandOf, programsInWords, quoted } from '../../src/renderer/ui/programs'
import { equipmentIn, roomTemperature, systemsOf } from '../../src/renderer/ui/systems'
import { TimeControl, timeInWords } from '../../src/renderer/ui/time'
import { View } from '../../src/renderer/ui/view'
import type {
  ClockMode,
  Command,
  Equipment,
  Launch,
  Model,
  Program,
  ProgramState,
} from '../../src/shared/api'
import { readRecording } from '../fixtures/recording'

const messages = readRecording().flatMap(({ received }) => (received ? [received] : []))
const model = messages.find((it) => it.type === 'model')
const first = messages.find((it) => it.type === 'state')
if (!model || !first) throw new Error('The recording has no building')

/** The recorded building at its start, with `changes` in its state and in its model. */
function building(changes: Partial<StateMessage> = {}, modelChanges: Partial<Model> = {}) {
  return firstMoment(
    { ...model, ...modelChanges } as Model,
    { ...first, ...changes } as StateMessage,
  )
}

const LIVE: ClockMode = { type: 'live' }

const ownProgram = (state: ProgramState, changes: Partial<Program> = {}): Program => ({
  equipment: 'heater-1',
  port: 7021,
  state,
  timing: 'in-step',
  ...changes,
})

const fast = (speed: number): ClockMode => ({ type: 'fast', speed })

it('knows which equipment belongs to a system', () => {
  const now = building()
  expect(equipmentIn(now, 'air')).toEqual(['ahu-1'])
  expect(equipmentIn(now, 'heat')).toEqual(['ahu-1', 'heat-source-1', 'shut-off-valve-1'])
  expect(equipmentIn(now, 'net')).toEqual(['ahu-1', 'room-unit-1'])
  expect(equipmentIn(now, 'all')).toEqual([])
})

describe('the time bar', () => {
  const words = (changes: Partial<StateMessage>) => timeInWords(building(changes))

  it('shows the true speed when the core reports a lower one than the chosen one', () => {
    const now = words({ mode: fast(600), true_speed: 312.4 })
    expect(now).toMatchObject({
      chosen: 600,
      trueSpeed: '312×',
      slower: true,
      pace: 'Slower than 600×',
    })
    expect(words({ mode: { type: 'live' }, true_speed: 0.42 })).toMatchObject({
      chosen: 1,
      trueSpeed: '0.4×',
      slower: true,
    })
  })

  it('shows a slightly lower speed too, without calling it slow', () => {
    expect(words({ mode: fast(600), true_speed: 570 })).toMatchObject({
      trueSpeed: '570×',
      slower: false,
      pace: 'A night takes about a minute',
    })
  })

  it('does not let the speed flicker around the chosen one', () => {
    for (const measured of [59.1, 60, 60.9]) {
      expect(words({ mode: fast(60), true_speed: measured }).trueSpeed).toBe('60×')
    }
    expect(words({ mode: { type: 'live' }, true_speed: 0.99 }).trueSpeed).toBe('1×')
  })

  it('has no true speed until the core has measured one', () => {
    expect(words({ mode: fast(60), true_speed: null })).toMatchObject({
      trueSpeed: '–',
      slower: false,
    })
  })

  it('says that time stands still', () => {
    expect(words({ mode: { type: 'paused' }, true_speed: 0 })).toMatchObject({
      paused: true,
      chosen: undefined,
      trueSpeed: '0×',
      pace: 'Paused',
    })
  })

  it('says that outside software is not waited for, but only at high speed', () => {
    const tooFast = (mode: ClockMode) => words({ mode }).tooFastForOthers
    expect(tooFast(fast(600))).toBe(true)
    expect(tooFast(fast(60))).toBe(true)
    expect(tooFast({ type: 'live' })).toBe(false)
    expect(tooFast({ type: 'paused' })).toBe(false)
  })

  it('says that the building waits for a program', () => {
    const program = ownProgram('waiting-for-answer')
    expect(words({ mode: { type: 'live' }, programs: [program] }).pace).toBe(
      'Waiting for your program',
    )
    // Only a program that has never been there holds the time before it connects.
    const starting = ownProgram('needs-permission')
    const heldBy = (held_by: string[]) => words({ programs: [starting], held_by, mode: LIVE }).pace
    expect(heldBy(['the program of heater-1'])).toBe('Waiting for your program')
    expect(heldBy(['the program of heater-2'])).toBe('Real time')
  })

  it('shows the time and date of the building, whatever the time zone of this computer', () => {
    const time = '2026-03-29T02:30:07.500'
    expect(words({ time, mode: { type: 'live' } })).toMatchObject({
      clock: '02:30',
      seconds: ':07',
      date: 'Sun 29 Mar',
    })
    // They would only flicker.
    expect(words({ time, mode: fast(60) }).seconds).toBe('')
  })
})

describe('your own programs', () => {
  const launch: Launch = {
    path: 'C:\\Program Files\\nodejs\\node.exe',
    arguments: ['controller.mjs', '--name', 'my heater'],
    folder: 'C:\\own-heater',
    fingerprint: '12ab',
    has_changed: false,
  }
  const words = (program: Program) => programsInWords(building({ programs: [program] }))[0]

  it('say why one does not run, and what that means', () => {
    const gone = words(ownProgram('gone', { launch, ended: 'it ended (exit code: 1)' }))
    expect(gone).toMatchObject({
      status: 'Stopped',
      light: 'bad',
      canStart: true,
      canStop: false,
    })
    expect(gone?.note).toContain('it ended (exit code: 1). The equipment has a dead controller')
    const late = words(ownProgram('not-answering', { launch, ended: 'it did not answer' }))
    expect(late).toMatchObject({ light: 'bad', canStart: true, canStop: true })
    expect(words(ownProgram('free-running', { launch }))).toMatchObject({ light: 'good', note: '' })
  })

  it('cannot be started here when you start them yourself', () => {
    expect(words(ownProgram('waiting-to-connect'))).toMatchObject({
      status: 'Not connected',
      place: 'You start it yourself, on 127.0.0.1:7021',
      canStart: false,
      canStop: false,
    })
  })

  it('name the field that was wrong in an answer', () => {
    const problem = { field: 'actuators.heater', message: 'must be a number in %' }
    expect(words(ownProgram('in-step', { problem }))?.problem).toBe(
      'Its answer was wrong. actuators.heater: must be a number in %',
    )
  })

  it('have a command that hides nothing', () => {
    expect(commandOf(launch)).toBe('node.exe controller.mjs --name "my heater"')
    // This sign turns the direction of the text around.
    expect(quoted('a\u202Eb')).toBe('a<U+202E>b')
    expect(quoted('one\ntwo')).toBe('one<U+000A>two')
    expect(quoted('')).toBe('""')
  })
})

describe('the speed buttons', () => {
  const send = vi.fn<(command: Command) => Promise<Outcome>>(() =>
    Promise.resolve({ accepted: true }),
  )
  const refused = vi.fn()
  let control: TimeControl

  beforeEach(() => {
    vi.clearAllMocks()
    control = new TimeControl(send, refused)
  })

  const lastMode = () => {
    const command = send.mock.lastCall?.[0]
    return command?.type === 'set-mode' ? command.mode : undefined
  }

  it('ask the core for the speed', () => {
    control.setSpeed(1)
    expect(lastMode()).toEqual({ type: 'live' })
    control.setSpeed(600)
    expect(lastMode()).toEqual(fast(600))
  })

  it('go on after a pause at the speed from before it, whoever set that', () => {
    control.follow(fast(60))
    control.togglePause()
    expect(lastMode()).toEqual({ type: 'paused' })
    control.follow({ type: 'paused' })
    control.togglePause()
    expect(lastMode()).toEqual(fast(60))
  })

  it('go on in real time when the building was paused from the start', () => {
    control.follow({ type: 'paused' })
    control.togglePause()
    expect(lastMode()).toEqual({ type: 'live' })
  })

  it('tell why the core refused', async () => {
    const reason = 'the building is not running'
    control = new TimeControl(() => Promise.resolve({ accepted: false, reason }), refused)
    control.setSpeed(60)
    await vi.waitFor(() => {
      expect(refused).toHaveBeenCalledWith(reason)
    })
  })
})

describe('the systems list', () => {
  const list = (it: Building) => systemsOf(it).map(({ id, value }) => [id, value])

  it('has the systems of this building, with one live value each', () => {
    const points = {
      ...first.points,
      'ahu-1/air-flow': { true_value: 149.6, measured: 151 },
      'ahu-1/heating-valve': { commanded: 40, true_value: 38.2, measured: 38 },
      'room-unit-1/room-temperature': { true_value: 20.96, measured: 21.2 },
    }
    expect(list(building({ points }))).toEqual([
      ['all', ''],
      ['air', '150 l/s'],
      ['heat', 'valve 38 %'],
      ['net', '2 devices'],
      ['temp', '21.0 °C'],
      ['none', ''],
    ])
  })

  it('leaves out what a building does not have', () => {
    expect(list(building({ points: {} }, { equipment: [], points: [] }))).toEqual([
      ['all', ''],
      ['none', ''],
    ])
  })

  it('gets electricity with equipment that measures its power', () => {
    const points = { ...first.points, 'heater-1/power': { true_value: 1.96, measured: 1.96 } }
    const range = { unit: 'kW', min: 0, max: 10 }
    const infos = [
      ...model.points,
      { id: 'heater-1/power', kind: 'sensor' as const, writable: false, range },
    ]
    expect(list(building({ points }, { points: infos }))).toContainEqual(['el', '2.0 kW'])
  })

  it('counts each room once, and a large room for more than a small one', () => {
    const [room] = model.rooms
    const unit = model.equipment.find(({ id }) => id === 'room-unit-1')
    if (!room || !unit) throw new Error('The recording has no room with a room unit')
    const inRoom = (id: string, roomId: string): Equipment => ({ ...unit, id, room: roomId })
    const size = { ...room.size, width_m: room.size.width_m * 3 }
    const at = (celsius: number) => ({ true_value: celsius, measured: 0 })
    const now = building(
      {
        points: {
          'a/room-temperature': at(20),
          'b/room-temperature': at(20),
          'c/room-temperature': at(24),
        },
      },
      {
        rooms: [room, { ...room, id: 'large', size }],
        equipment: [inRoom('a', room.id), inRoom('b', room.id), inRoom('c', 'large')],
      },
    )
    expect(roomTemperature(now)).toBeCloseTo(23)
  })
})

describe('the history of the room temperature', () => {
  it('keeps the last 24 hours', () => {
    const history = new History()
    for (let hour = 0; hour <= 30; hour += 1) history.add(hour * 3600, hour)
    expect(history.samples[0]).toEqual({ seconds: 6 * 3600, value: 6 })
    expect(history.samples.at(-1)).toEqual({ seconds: 30 * 3600, value: 30 })
  })

  it('takes a sample every other minute, however often it gets a value', () => {
    const history = new History()
    const added = [0, 30, 60, 119, 120, 150].map((seconds) => history.add(seconds, 21))
    expect(added).toEqual([true, false, false, false, true, false])
  })

  it('begins again when the building does', () => {
    const history = new History()
    history.add(0, 21)
    history.add(3600, 20)
    expect(history.add(0, 21)).toBe(true)
    expect(history.samples).toEqual([{ seconds: 0, value: 21 }])
  })
})

describe('the view', () => {
  it('tells of a change, but not of the same choice again', () => {
    const view = new View()
    const listener = vi.fn()
    view.subscribe(listener)
    view.system = 'air'
    view.system = 'air'
    view.screen = 'bms'
    expect(view).toMatchObject({ system: 'air', screen: 'bms' })
    expect(listener).toHaveBeenCalledTimes(2)
  })

  it('looks at one thing in the building, until a system or the BMS is chosen', () => {
    const view = new View()
    const unit = { kind: 'equipment', id: 'ahu-1' } as const
    view.screen = 'bms'
    view.selected = unit
    expect(view).toMatchObject({ screen: 'building', selected: unit })
    const listener = vi.fn()
    view.subscribe(listener)
    view.selected = { ...unit }
    expect(listener).not.toHaveBeenCalled()
    // Also the system that was chosen before
    view.system = 'all'
    expect(view.selected).toBeNull()
    view.selected = unit
    view.screen = 'bms'
    expect(view.selected).toBeNull()
    expect(listener).toHaveBeenCalledTimes(3)
  })
})

it('writes numbers with a real minus sign, and no minus before zero', () => {
  expect(formatNumber(-10.25, 1)).toBe('−10.3')
  expect(formatNumber(-0.04, 1)).toBe('0.0')
  expect(formatNumber(312.4)).toBe('312')
})

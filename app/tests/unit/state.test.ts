import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { StateMessage } from '../../src/renderer/state/building'
import type { Outcome } from '../../src/renderer/state/commands'
import { Store } from '../../src/renderer/state/store'
import type { ClientMessage, PointValues } from '../../src/shared/api'
import { readRecording } from '../fixtures/recording'

const VALVE = 'ahu-1/heating-valve'

const recording = readRecording()
const received = recording.flatMap(({ at, received }) => (received ? [{ at, received }] : []))
const states = received.flatMap(({ at, received }) =>
  received.type === 'state' ? [{ at, state: received }] : [],
)
const model = received.flatMap(({ received }) => (received.type === 'model' ? [received] : []))[0]
const [first] = states
const last = states.at(-1)
if (!model || !first || !last) throw new Error('The recording has no building')

let store: Store

beforeEach(() => {
  store = new Store()
})

function playAll(): void {
  for (const { at, received: message } of received) store.receive(message, at)
}

/** The current building, which must be there. */
function building() {
  if (!store.building) throw new Error('The store has no building')
  return store.building
}

describe('the newest state', () => {
  it('is there from the first state on', () => {
    expect(store.status).toBe('starting')
    store.receive(model, 0)
    expect(store.building).toBeUndefined()
    store.receive(first.state, 0)
    expect(store.status).toBe('running')
    expect(building().model.name).toBe(model.name)
    expect([...building().points.keys()].sort()).toEqual(model.points.map(({ id }) => id).sort())
  })

  it('has the last values that were sent for every point', () => {
    playAll()
    const expected = new Map<string, PointValues>()
    for (const { state } of states) {
      for (const [point, values] of Object.entries(state.points)) expected.set(point, values)
    }
    expect(building().points).toEqual(expected)
    expect(building()).toMatchObject({
      time: last.state.time,
      seconds: last.state.seconds,
      mode: { type: 'paused' },
    })
  })

  it('has the whole activity list in order', () => {
    playAll()
    expect(building().activity).toEqual(states.flatMap(({ state }) => state.activity))
    expect(building().activity).toContainEqual(
      expect.objectContaining({ who: 'You', point: VALVE, change: 'hand', new: 80 }),
    )
  })

  it('has the last lines that a program has printed', () => {
    const program = {
      equipment: 'heater-1',
      port: 1,
      state: 'in-step',
      timing: 'in-step',
      is_yours: false,
      message_count: 0,
    } as const
    const print = (lines?: string[]) => {
      const programs = [lines ? { ...program, new_output: lines } : program]
      store.receive({ ...first.state, programs }, 0)
      return building().programs[0]?.output
    }
    store.receive(model, 0)
    expect(print()).toEqual([])
    expect(print(['one', 'two'])).toEqual(['one', 'two'])
    const before = print(['three'])
    expect(before).toEqual(['one', 'two', 'three'])
    // The panel sees by this that there is nothing to do.
    expect(print()).toBe(before)

    const many = Array.from({ length: 199 }, (_, i) => String(i))
    expect(print(many)).toEqual(['three', ...many])
  })

  it('leaves the moments before it as they were', () => {
    store.receive(model, 0)
    store.receive(first.state, 0)
    const before = building()
    const copy = structuredClone(before)
    playAll()
    expect(before).toEqual(copy)
  })

  it('follows a change of the building', () => {
    playAll()
    const left = model.points.filter(({ id }) => id !== VALVE)
    const change: StateMessage = {
      ...last.state,
      model: { equipment: [], points: left },
      points: {},
      activity: [],
    }
    store.receive(change, last.at + 50)
    expect(building().model).toMatchObject({ name: model.name, rooms: model.rooms, equipment: [] })
    expect(building().points.has(VALVE)).toBe(false)
    expect(building().points.size).toBe(left.length)
    expect(store.smoothed(VALVE, last.at + 60)).toBeUndefined()
  })

  it('begins anew with another core', () => {
    playAll()
    store.setStatus('stopped')
    expect(building().seconds).toBe(last.state.seconds)

    store.receive(model, 0)
    store.receive(first.state, 0)
    expect(store.status).toBe('running')
    expect(building().seconds).toBe(first.state.seconds)
    expect(building().activity).toEqual(first.state.activity)
    expect(store.smoothed(VALVE, 0)).toBe(first.state.points[VALVE]?.true_value)
  })

  it('tells its listeners until they stop listening', () => {
    const listener = vi.fn()
    const stop = store.subscribe(listener)
    playAll()
    expect(listener).toHaveBeenCalledTimes(states.length)
    stop()
    store.setStatus('stopped')
    expect(listener).toHaveBeenCalledTimes(states.length)
  })
})

describe('the smoothed values', () => {
  it('move evenly to the newest value, which panels show at once', () => {
    let moves = 0
    let previous: number | undefined
    for (const { at, received: message } of received) {
      const shown = store.smoothed(VALVE, at)
      store.receive(message, at)
      if (message.type !== 'state') continue
      const value = building().points.get(VALVE)?.true_value as number
      const gap = at - (previous ?? at)
      previous = at
      if (shown === undefined || shown === value || gap > 250) continue
      moves += 1
      expect(store.smoothed(VALVE, at)).toBeCloseTo(shown)
      expect(store.smoothed(VALVE, at + gap / 2)).toBeCloseTo((shown + value) / 2)
      expect(store.smoothed(VALVE, at + gap)).toBe(value)
      expect(store.smoothed(VALVE, at + 10 * gap)).toBe(value)
    }
    expect(moves).toBeGreaterThan(5)
  })

  it('never jump, also when messages come early or late', () => {
    // Messages about 50 ms apart, but one is late and the next one early.
    const times = [0, 50, 130, 150, 200]
    const values = [0, 10, 20, 30, 40]
    store.receive(model, 0)
    let shown = 0
    times.forEach((at, i) => {
      const points = { [VALVE]: { true_value: values[i] ?? 0 } }
      store.receive({ ...first.state, points }, at)
      for (let now = at; now < (times[i + 1] ?? at + 100); now += 1) {
        const value = store.smoothed(VALVE, now) ?? NaN
        expect(value).toBeGreaterThanOrEqual(shown)
        expect(value - shown).toBeLessThan(2)
        shown = value
      }
    })
    expect(shown).toBe(40)
  })

  it('are only there for true numbers', () => {
    playAll()
    const others = [...building().points].filter(([, it]) => typeof it.true_value !== 'number')
    expect(others.length).toBeGreaterThan(0)
    for (const [point] of others) expect(store.smoothed(point, last.at)).toBeUndefined()
  })
})

describe('commands', () => {
  it('get the answers that the core gave', async () => {
    const sent: ClientMessage[] = []
    const outcomes: Promise<Outcome>[] = []
    store.commands.connected((message) => sent.push(message))
    for (const line of recording) {
      if (line.sent) outcomes.push(store.commands.send(line.sent.command))
      else store.receive(line.received, line.at)
    }

    expect(sent).toEqual(recording.flatMap((line) => line.sent ?? []))
    const expected = received.flatMap(({ received: message }): Outcome[] => {
      if (message.type === 'accepted') return [{ accepted: true }]
      if (message.type === 'refused') return [{ accepted: false, reason: message.reason }]
      return []
    })
    expect(await Promise.all(outcomes)).toEqual(expected)
    expect(expected).toContainEqual({ accepted: false, reason: 'the point can only be read' })
  })

  it('are refused when the core is gone', async () => {
    const reason = 'the building is not running'
    const command = { type: 'set-auto', point: VALVE } as const
    expect(await store.commands.send(command)).toEqual({ accepted: false, reason })

    store.commands.connected(() => undefined)
    const waiting = store.commands.send(command)
    store.commands.disconnected()
    expect(await waiting).toEqual({ accepted: false, reason })
    expect(await store.commands.send(command)).toEqual({ accepted: false, reason })
  })
})

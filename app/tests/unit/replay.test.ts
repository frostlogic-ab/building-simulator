import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { peopleIn } from '../../src/renderer/building/conditions'
import type { Building } from '../../src/renderer/state/building'
import { Replay } from '../../src/renderer/state/replay'
import { Store } from '../../src/renderer/state/store'
import {
  changesIn,
  formatDuration,
  formatPeriod,
  formatSize,
  recordingInWords,
  timeAfter,
} from '../../src/renderer/ui/recordings-in-words'
import type {
  ClientMessage,
  ClockMode,
  Command,
  Model,
  PointValues,
  Recording,
  Sample,
  ServerMessage,
} from '../../src/shared/api'
import { readRecording } from '../fixtures/recording'

const VALVE = 'ahu-1/heating-valve'
const FILE = 'One room 1.bsimrun'
/** Simulated seconds from one sample to the next, and samples in each part, as the core has them. */
const INTERVAL = 10
const PART = 60
const COUNT = 150
const FIRST = 3600
const LAST = FIRST + (COUNT - 1) * INTERVAL

const messages = readRecording().flatMap(({ received }) => (received ? [received] : []))
const model = messages.find((it) => it.type === 'model')
const live = messages.find((it) => it.type === 'state')
if (!model || !live) throw new Error('The recording has no building')

const { weather } = live

// Something is taken away and comes back in the first part. Then it is taken away once more, and
// comes back in the second part.
const { type: _, ...whole } = model
const removed = whole.equipment.find(({ id }) => id === 'room-unit-1')
if (!removed) throw new Error('The building has no room unit')
const isOfRemoved = (point: string) => point.startsWith('room-unit-1/')
const without: Partial<Model> = {
  equipment: whole.equipment.filter((it) => it !== removed),
  points: whole.points.filter(({ id }) => !isOfRemoved(id)),
}
const REMOVED_AT = FIRST + 305
const BACK_AT = FIRST + 505
const REMOVED_AGAIN_AT = FIRST + 555
const BACK_AGAIN_AT = FIRST + 725
const back: Partial<Model> = { equipment: whole.equipment, points: whole.points }
const changes = [
  { seconds: REMOVED_AT, model: without },
  { seconds: BACK_AT, model: back },
  { seconds: REMOVED_AGAIN_AT, model: without },
  { seconds: BACK_AGAIN_AT, model: back },
]
/** After how many changes a time is. */
const changesBefore = (seconds: number) => changes.filter((it) => it.seconds <= seconds).length
const isRemovedAt = (seconds: number) => changesBefore(seconds) % 2 === 1

const [entry] = messages.flatMap((it) => (it.type === 'state' ? it.activity : []))
if (!entry) throw new Error('Nothing was changed in the recording')
const activity = [0, ...changes.map(({ seconds }) => seconds)].map((seconds) => ({
  seconds,
  entries: [{ ...entry, seconds, who: seconds === 0 ? 'the BMS' : 'You' }],
}))

/** The heating valve moves in every sample. */
const valveAt = (seconds: number) => (seconds - FIRST) / INTERVAL / 2

/**
 * One sample. The first one of a part has every value, and so has the first one after a change of
 * the model, as the core writes them. Every other one has only what is new.
 */
function sampleAt(index: number): Sample {
  const seconds = FIRST + index * INTERVAL
  const points: Record<string, PointValues> = {}
  const isWhole = index % PART === 0 || changesBefore(seconds) !== changesBefore(seconds - INTERVAL)
  for (const [id, values] of Object.entries(live?.points ?? {})) {
    if (isOfRemoved(id) && isRemovedAt(seconds)) continue
    if (isWhole) points[id] = values
  }
  const valve = live?.points[VALVE]
  if (!valve) throw new Error('The recording has no heating valve')
  points[VALVE] = { ...valve, true_value: valveAt(seconds) }
  const time = timeAfter(whole.start, seconds)
  return { time, seconds, weather, programs: [], silent: [], points }
}

const samples = Array.from({ length: COUNT }, (_, index) => sampleAt(index))
const recording: Recording = {
  file: FILE,
  interval: INTERVAL,
  first: FIRST,
  last: LAST,
  parts: [0, 1, 2].map((part) => FIRST + part * PART * INTERVAL),
  model: whole,
  changes,
  activity,
  bms: ['the BMS'],
}

let store: Store
let replay: Replay
let commands: Command[]
/** How long the core takes to read a part, in milliseconds. */
let slowness: number
let brokenPart: number | undefined
/** What is in the file. */
let file: { recording: Recording; samples: readonly Sample[] }

function answer({ id, command }: ClientMessage): ServerMessage {
  if (command.type === 'open-recording') {
    return { type: 'recording', id, recording: file.recording }
  }
  if (command.type === 'read-recording') {
    const { part } = command
    if (part === brokenPart) return { type: 'refused', id, reason: 'the file is gone' }
    const found = file.samples.slice(part * PART, (part + 1) * PART)
    return { type: 'recording-part', id, samples: found }
  }
  return { type: 'accepted', id }
}

beforeEach(() => {
  vi.useFakeTimers()
  store = new Store()
  replay = new Replay(store)
  commands = []
  slowness = 0
  brokenPart = undefined
  file = { recording, samples }
  store.commands.connected((message) => {
    commands.push(message.command)
    const delay = message.command.type === 'read-recording' ? slowness : 0
    setTimeout(() => {
      store.receive(answer(message), performance.now())
    }, delay)
  })
  store.receive(model, 0)
  tellLive({ type: 'fast', speed: 60 })
})

afterEach(() => {
  replay.close()
  vi.useRealTimers()
})

function tellLive(mode: ClockMode): void {
  if (live) store.receive({ ...live, mode }, performance.now())
}

function tellRoom(celsius: number): void {
  if (live) store.receive({ ...live, room_temperatures: { 'room-1': celsius } }, performance.now())
}

function tellPeople(people: number): void {
  if (live) store.receive({ ...live, people_in_rooms: { 'room-1': people } }, performance.now())
}

async function open(): Promise<void> {
  const opened = replay.open(FILE)
  await vi.advanceTimersByTimeAsync(10)
  expect(await opened).toEqual({ accepted: true })
}

async function jump(seconds: number): Promise<void> {
  const jumped = replay.jump(seconds)
  await vi.advanceTimersByTimeAsync(slowness + 10)
  await jumped
}

function building(): Building {
  if (!store.building) throw new Error('The store has no building')
  return store.building
}

/** The building without how fast it is played. */
function shown() {
  const { mode, true_speed, ...rest } = building()
  return rest
}

const has = (equipment: string) => building().model.equipment.some(({ id }) => id === equipment)
const trueValve = () => building().points.get(VALVE)?.true_value

const PAUSED: ClockMode = { type: 'paused' }
const fast = (speed: number): ClockMode => ({ type: 'fast', speed })

describe('the temperature of the rooms', () => {
  /** The room gets warmer by 0.1 °C in each sample. */
  const roomAt = (seconds: number) => 20 + (seconds - FIRST) / INTERVAL / 10

  it('is that of the recording, also after a jump, and not that of the building that runs', async () => {
    tellRoom(5)
    const warmer = samples.map((sample) => ({
      ...sample,
      room_temperatures: { 'room-1': roomAt(sample.seconds) },
    }))
    file = { recording, samples: warmer }
    await open()
    replay.setMode(PAUSED)
    expect(building().roomTemperatures.get('room-1')).toBeCloseTo(roomAt(FIRST))
    const later = FIRST + 1000
    await jump(later)
    expect(building().roomTemperatures.get('room-1')).toBeCloseTo(roomAt(later))
    replay.close()
    expect(building().roomTemperatures.get('room-1')).toBe(5)
  })

  it('is left to the devices in a recording that does not have it', async () => {
    tellRoom(5)
    await open()
    expect(building().roomTemperatures.size).toBe(0)
  })
})

describe('the people in the rooms', () => {
  it('are those of the recording, also after a jump, and not those of the building that runs', async () => {
    const [room] = building().model.rooms
    if (!room) throw new Error('The building has no room')
    /** One more person in each sample. */
    const peopleAt = (seconds: number) => Math.floor((seconds - FIRST) / INTERVAL) + 1
    tellPeople(50)
    const busier = samples.map((sample) => ({
      ...sample,
      people_in_rooms: { 'room-1': peopleAt(sample.seconds) },
    }))
    file = { recording, samples: busier }
    await open()
    replay.setMode(PAUSED)
    expect(building().peopleInRooms.get('room-1')).toBe(1)
    const later = FIRST + 1000
    await jump(later)
    expect(peopleAt(later)).toBeGreaterThan(1)
    expect(peopleIn(building(), room)).toBe(peopleAt(later))
    replay.close()
    expect(peopleIn(building(), room)).toBe(50)
  })

  it('come from the hours of the room in a recording that does not have them', async () => {
    await open()
    expect(building().peopleInRooms.size).toBe(0)
  })
})

describe('the frost and the cases of cabinets', () => {
  it('are those of each sample, also after a jump', async () => {
    const at = (seconds: number) => ({
      frost: { 'cabinet-1/coil': { mass: seconds / 1e5, filled: 0.1, drains: 0.5 } },
      cases: { 'cabinet-1/case': { spill: seconds / 100, mist: 2 } },
    })
    file = { recording, samples: samples.map((it) => ({ ...it, ...at(it.seconds) })) }
    await open()
    for (const seconds of [FIRST, LAST, FIRST + 20]) {
      await jump(seconds)
      expect(building()).toMatchObject(at(seconds))
    }
  })
})

describe('a jump', () => {
  it('gives the same state as playing up to that time', async () => {
    await open()
    replay.setMode(PAUSED)
    const played = new Map([[building().seconds, shown()]])
    store.subscribe(() => {
      if (store.status === 'replay') played.set(building().seconds, shown())
    })
    replay.setMode(fast(200))
    await vi.advanceTimersByTimeAsync(10_000)
    expect(building().seconds).toBe(LAST)
    // At 200×, each sample comes on its own.
    expect([...played.keys()]).toEqual(samples.map(({ seconds }) => seconds))

    // Backwards, so that nothing is left from the way there.
    for (const [seconds, then] of [...played].reverse()) {
      await jump(seconds)
      expect(shown(), `at ${String(seconds)} s`).toEqual(then)
    }
  })

  it('gives the same state when playing leaves out samples', async () => {
    await open()
    replay.setMode(fast(2400))
    await vi.advanceTimersByTimeAsync(400)
    replay.setMode(PAUSED)
    const played = shown()
    expect(played.seconds).toBeGreaterThan(BACK_AGAIN_AT)
    await jump(FIRST)
    await jump(played.seconds)
    expect(shown()).toEqual(played)
  })

  it('shows the last sample before a time between two of them', async () => {
    await open()
    replay.setMode(PAUSED)
    await jump(FIRST + 97)
    expect(building().seconds).toBe(FIRST + 90)
    expect(trueValve()).toBe(valveAt(FIRST + 90))
    expect(replay.seconds).toBe(FIRST + 97)
  })

  it('stays inside the recording', async () => {
    await open()
    replay.setMode(PAUSED)
    await jump(-Infinity)
    expect(building().seconds).toBe(FIRST)
    await jump(Infinity)
    expect(building().seconds).toBe(LAST)
  })

  it('that comes last counts, also when an earlier one is slower', async () => {
    await open()
    replay.setMode(PAUSED)
    slowness = 500
    const far = replay.jump(LAST)
    slowness = 0
    const near = replay.jump(FIRST + 20)
    await vi.advanceTimersByTimeAsync(1000)
    await Promise.all([far, near])
    expect(building().seconds).toBe(FIRST + 20)
  })

  it('begins another past, and the values do not glide there', async () => {
    await open()
    replay.setMode(PAUSED)
    const before = store.past
    expect(before).not.toBe(0)
    await jump(FIRST + 1000)
    expect(store.past).not.toBe(before)
    expect(store.smoothed(VALVE, performance.now())).toBe(valveAt(FIRST + 1000))
  })
})

describe('playing', () => {
  it('shows a change of the equipment at its time', async () => {
    await open()
    replay.setMode(PAUSED)
    await jump(REMOVED_AT - 6)
    expect(has('room-unit-1')).toBe(true)
    expect(building().activity).toHaveLength(1)
    replay.setMode({ type: 'live' })
    await vi.advanceTimersByTimeAsync(5000)
    expect(has('room-unit-1')).toBe(true)
    await vi.advanceTimersByTimeAsync(7000)
    expect(has('room-unit-1')).toBe(false)
    expect([...building().points.keys()].some(isOfRemoved)).toBe(false)
    expect(building().activity).toHaveLength(2)
  })

  it('has all values of equipment that comes back, and not only those that are new', async () => {
    const values = () => [...building().points.keys()].filter(isOfRemoved).sort()
    await open()
    replay.setMode(PAUSED)
    const before = values()
    expect(before).not.toEqual([])
    await jump(BACK_AT - 10)
    expect(values()).toEqual([])
    replay.setMode({ type: 'live' })
    await vi.advanceTimersByTimeAsync(20_000)
    expect(building().seconds).toBeLessThan(REMOVED_AGAIN_AT)
    expect(values()).toEqual(before)
    await jump(BACK_AT + 5)
    expect(values()).toEqual(before)
  })

  it('has them too when it was gone and came back while the time stood still', async () => {
    // The clock was paused at the last sample. Undo brought it back, and that made one sample more.
    const seconds = REMOVED_AT + 5
    const upToThere = samples.filter((it) => it.seconds <= seconds)
    const [first, last] = [samples[0], upToThere.at(-1)]
    if (!first || !last) throw new Error('There are no samples')
    file = {
      samples: [...upToThere, { ...last, points: first.points }],
      recording: {
        ...recording,
        last: seconds,
        parts: [FIRST],
        changes: [
          { seconds, model: without },
          { seconds, model: back },
        ],
      },
    }
    await open()
    replay.setMode(PAUSED)
    await jump(seconds)
    expect(has('room-unit-1')).toBe(true)
    expect([...building().points.keys()].sort()).toEqual(whole.points.map(({ id }) => id).sort())
  })

  it('goes as fast as it is asked to, stands still, and stops at the end', async () => {
    await open()
    replay.setMode(fast(60))
    await vi.advanceTimersByTimeAsync(5000)
    expect(replay.seconds - FIRST).toBeGreaterThan(290)
    expect(replay.seconds - FIRST).toBeLessThan(310)
    replay.setMode(PAUSED)
    const { seconds } = replay
    await vi.advanceTimersByTimeAsync(5000)
    expect(replay.seconds).toBe(seconds)
    expect(building().mode).toEqual(PAUSED)

    replay.setMode(fast(600))
    expect(building().mode).toEqual(fast(600))
    await vi.advanceTimersByTimeAsync(5000)
    expect(replay.seconds).toBe(LAST)
    expect(building()).toMatchObject({ seconds: LAST, mode: PAUSED })

    // From there it begins again.
    replay.setMode(fast(60))
    await vi.advanceTimersByTimeAsync(1000)
    expect(building().seconds).toBeLessThan(FIRST + 100)
  })

  it('waits for a part that is slow to read, and leaves nothing out', async () => {
    await open()
    slowness = 4000
    const played = new Set<number>()
    store.subscribe(() => played.add(building().seconds))
    replay.setMode(fast(200))
    await vi.advanceTimersByTimeAsync(3900)
    expect(building().seconds).toBe(FIRST + (PART - 1) * INTERVAL)
    await vi.advanceTimersByTimeAsync(20_000)
    // It may catch up a little when the part is there, but it does not jump to where it would be.
    const steps = [...played].sort((a, b) => a - b).map((at, i, all) => at - (all[i - 1] ?? at))
    expect(Math.max(...steps)).toBeLessThanOrEqual(2 * INTERVAL)
    const then = shown()
    await jump(FIRST)
    await jump(LAST)
    expect(shown()).toEqual(then)
  })

  it('names the BMS in the activity list', async () => {
    await open()
    expect(building().activity[0]?.who).toBe('BMS')
  })
})

describe('following the clock of a film', () => {
  let filmed: number
  const advance = async (seconds: number) => {
    filmed += seconds * 1000
    const advanced = replay.advance(seconds)
    // It may need more than one part, one after the other.
    await vi.advanceTimersByTimeAsync(2 * slowness + 10)
    await advanced
  }

  beforeEach(async () => {
    await open()
    replay.setMode(fast(60))
    filmed = 0
    replay.follow(() => filmed)
  })

  it('goes on by exactly what it is told, however long a frame takes', async () => {
    await vi.advanceTimersByTimeAsync(5000)
    expect(building().seconds).toBe(FIRST)
    for (let frame = 0; frame < 30; frame++) await advance(1 / 30)
    expect(replay.seconds).toBeCloseTo(FIRST + 60)
    expect(trueValve()).toBeCloseTo(valveAt(FIRST + 60))
  })

  it('waits for a part of the recording that is read slowly', async () => {
    slowness = 3000
    const to = PART * INTERVAL + 20
    await advance(to / 60)
    expect(replay.seconds).toBeCloseTo(FIRST + to)
    expect(trueValve()).toBeCloseTo(valveAt(FIRST + to))
  })

  it('stands still at the end', async () => {
    await advance((LAST - FIRST) / 60 + 5)
    expect(replay.seconds).toBe(LAST)
    await advance(1)
    expect(replay.seconds).toBe(LAST)
  })

  it('follows the computer again after it, and leaves nothing out', async () => {
    await vi.advanceTimersByTimeAsync(5000)
    replay.follow()
    await vi.advanceTimersByTimeAsync(1000)
    expect(replay.seconds).toBeGreaterThan(FIRST + 50)
    expect(replay.seconds).toBeLessThan(FIRST + 70)
  })
})

describe('the building that runs', () => {
  it('stands still in the meantime, and goes on as before', async () => {
    const before = building()
    await open()
    expect(commands).toContainEqual({ type: 'set-mode', mode: PAUSED })
    expect(store.status).toBe('replay')
    expect(store.live).toBe(before)

    // What the core tells of it is not shown.
    tellLive(PAUSED)
    expect(building().seconds).toBe(FIRST)

    replay.close()
    expect(store.status).toBe('running')
    expect(store.past).toBe(0)
    expect(building()).toBe(store.live)
    expect(commands.at(-1)).toEqual({ type: 'set-mode', mode: fast(60) })
  })

  it('cannot be changed while a recording is shown', async () => {
    await open()
    commands = []
    const outcome = await store.commands.send({ type: 'undo' })
    expect(outcome).toEqual({
      accepted: false,
      reason: 'this is a recording, and what is in it cannot be changed',
    })
    expect(commands).toEqual([])
    replay.close()
    const sent = store.commands.send({ type: 'undo' })
    await vi.advanceTimersByTimeAsync(10)
    expect(await sent).toEqual({ accepted: true })
  })

  it('is shown again when the file cannot be read on', async () => {
    const failed = vi.fn()
    replay.failed = failed
    brokenPart = 1
    await open()
    await vi.advanceTimersByTimeAsync(200)
    expect(failed).toHaveBeenCalledExactlyOnceWith('the file is gone')
    expect(store.status).toBe('running')
    expect(commands.at(-1)).toEqual({ type: 'set-mode', mode: fast(60) })
  })

  it('goes on when the recording cannot be opened', async () => {
    brokenPart = 0
    const opened = replay.open(FILE)
    await vi.advanceTimersByTimeAsync(20)
    expect(await opened).toEqual({ accepted: false, reason: 'the file is gone' })
    expect(store.status).toBe('running')
    expect(commands.at(-1)).toEqual({ type: 'set-mode', mode: fast(60) })
  })

  it('ends the recording when it is gone itself', async () => {
    await open()
    store.commands.disconnected()
    store.setStatus('stopped')
    expect(store.status).toBe('stopped')
    expect(replay.recording).toBeUndefined()
    expect(building()).toBe(store.live)
  })

  it('has nothing to save, and leaves what the building that runs has to save', async () => {
    store.receive({ ...live, has_unsaved_changes: true }, performance.now())
    await open()
    expect(building().has_unsaved_changes).toBe(false)
    expect(store.live?.has_unsaved_changes).toBe(true)
    replay.close()
    expect(building().has_unsaved_changes).toBe(true)
  })
})

describe('in words', () => {
  it('says how long and how large a recording is', () => {
    expect(formatDuration(0)).toBe('0:00:00')
    expect(formatDuration(3750.5)).toBe('1:02:30')
    expect(formatDuration(26 * 3600)).toBe('26:00:00')
    expect(formatSize(12_300)).toBe('13 kB')
    expect(formatSize(3_440_000)).toBe('3.4 MB')
    expect(formatSize(1_250_000_000)).toBe('1.3 GB')
  })

  it('says when it was', () => {
    const start = '2026-01-12T07:30:00'
    expect(timeAfter(start, 86_400)).toBe('2026-01-13T07:30:00')
    expect(formatPeriod(start, '2026-01-12T09:15:00')).toBe('Mon 12 Jan, 07:30 – 09:15')
    expect(formatPeriod(start, '2026-01-13T07:30:00')).toBe('Mon 12 Jan, 07:30 – Tue 13 Jan, 07:30')
    const info = { file: FILE, building: 'One room', from: start, bytes: 2e6, changed_ms: 0 }
    expect(recordingInWords({ ...info, length: 60 })).toBe('Mon 12 Jan, 07:30 · 0:01:00 · 2.0 MB')
    expect(recordingInWords({ ...info, length: null })).toContain('not ended')
  })

  it('marks the changes on the timeline, and not what came before it', () => {
    const length = LAST - FIRST
    expect(changesIn(recording)).toEqual([305, 505, 555, 725].map((at) => at / length))
  })
})

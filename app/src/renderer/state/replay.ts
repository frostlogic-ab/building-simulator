import type {
  ActivityEntry,
  ClockMode,
  ElectricFlow,
  Flow,
  Model,
  ModelChanges,
  PointId,
  PointValues,
  Recording,
  Sample,
} from '../../shared/api'
import type { StateMessage } from './building'
import type { Outcome } from './commands'
import type { Store } from './store'

/** The time between two looks at what is to be shown, in milliseconds. The core tells as often. */
const TICK = 50

/** The 3D view moves from one sample to the next in this time at most, in milliseconds. */
const LONGEST_MOVE = 1000
const SHORTEST_LONGEST_MOVE = 250

/** So many parts stay in memory. One has 60 samples. */
const KEPT_PARTS = 6
/** So many are read before they are needed. */
const PARTS_AHEAD = 2

/** A longer recording begins faster than real time, in simulated seconds. */
const LONG = 600

/** Which samples of a recording are shown already. */
interface Place {
  readonly part: number
  /** The last one that is shown. */
  readonly sample: number
}

/**
 * Plays a recording through the store, as if the core told of the building. The core reads the file,
 * one part at a time. It also has the building that runs, which stands still in the meantime.
 */
export class Replay {
  readonly #store: Store
  #recording: Recording | undefined
  /** The model after so many of its changes. The same model is the same object after every jump. */
  #models: Model[] = []
  /** In the order in which they were used, the last one at the end. */
  readonly #parts = new Map<number, Promise<readonly Sample[]>>()
  /** Those that are there already. */
  readonly #loaded = new Map<number, readonly Sample[]>()
  #place: Place = { part: 0, sample: -1 }
  /** How many of the changes of the model and of the activities are shown. */
  #changes = 0
  #activities = 0
  #seconds = 0
  #mode: ClockMode = { type: 'paused' }
  /** How the clock of the building went before. */
  #liveMode: ClockMode | undefined
  #ticked = 0
  #timer: ReturnType<typeof setInterval> | undefined
  /** Another one for each jump, so that a slow one cannot come after the next. */
  #jumps = 0
  #isJumping = false
  /** The time in the film that is being exported. Without one, the time is that of the computer. */
  #filmTime: (() => number) | undefined
  /** Hears why a recording that was played cannot go on. */
  failed: (reason: string) => void = () => undefined

  constructor(store: Store) {
    this.#store = store
    store.subscribe(() => {
      // The core is gone, and nobody can read on.
      if (this.#timer !== undefined && store.status !== 'replay') this.#forget()
    })
  }

  /** The one that is shown. */
  get recording(): Recording | undefined {
    return this.#recording
  }

  /** The simulated seconds since the start of the run. It goes on evenly between two samples. */
  get seconds(): number {
    return this.#seconds
  }

  /**
   * Goes on only when `advance` is called from now on, and by exactly so much. `now` is the time of
   * the film in milliseconds. Without it, the recording follows the clock of the computer again.
   */
  follow(now?: () => number): void {
    this.#filmTime = now
    this.#ticked = this.#now
  }

  /** Lets so many seconds of the film pass, and waits for the parts of the recording that it needs. */
  async advance(seconds: number): Promise<void> {
    const recording = this.#recording
    const speed = speedOf(this.#mode)
    if (!recording || speed === 0) return
    const to = this.#seconds + seconds * speed
    try {
      for (let { part } = this.#place; (recording.parts[part] ?? Infinity) <= to; part += 1) {
        await this.#load(part)
      }
    } catch (error) {
      this.#fail(error)
      return
    }
    if (this.#recording === recording) this.#pass(seconds)
  }

  /** Shows a recording from its beginning. The reason says why not. */
  async open(file: string): Promise<Outcome> {
    const store = this.#store
    const { commands } = store
    const opened = await commands.send({ type: 'open-recording', file })
    if (!opened.accepted) return opened
    if (opened.about?.type !== 'recording') return { accepted: false, reason: 'it was not read' }
    const { recording } = opened.about

    const mode = this.#liveMode ?? modeToGoOnWith(store.live?.mode)
    if (this.#recording) this.close()
    if (mode && mode.type !== 'paused') {
      const paused = await commands.send({ type: 'set-mode', mode: { type: 'paused' } })
      if (!paused.accepted) return paused
    }
    this.#recording = recording
    this.#liveMode = mode
    this.#models = [recording.model]
    try {
      await this.#load(0)
    } catch (error) {
      this.#forget()
      if (mode) await commands.send({ type: 'set-mode', mode })
      return { accepted: false, reason: reasonOf(error) }
    }
    store.startReplay(new Set(recording.bms))
    const isLong = recording.last - recording.first > LONG
    this.#mode = isLong ? { type: 'fast', speed: 60 } : { type: 'live' }
    this.#ticked = this.#now
    this.#timer = setInterval(() => {
      this.#tick()
    }, TICK)
    await this.jump(recording.first)
    return { accepted: true }
  }

  /** Goes back to the building, which goes on as before. */
  close(): void {
    if (!this.#recording) return
    const mode = this.#liveMode
    this.#forget()
    this.#store.endReplay()
    if (mode) void this.#store.commands.send({ type: 'set-mode', mode })
  }

  /** Pauses or plays, as the clock of the building does. At the end, it begins again. */
  setMode(mode: ClockMode): void {
    if (!this.#recording) return
    this.#mode = mode
    this.#ticked = this.#now
    if (mode.type !== 'paused' && this.#seconds >= this.#recording.last) {
      void this.jump(this.#recording.first)
    } else if (!this.#isJumping) {
      // Nothing is new but the mode.
      this.#show([])
    }
  }

  /** Shows the building as it was at this time, whatever was shown before. */
  async jump(to: number): Promise<void> {
    const recording = this.#recording
    if (!recording) return
    const seconds = Math.min(Math.max(to, recording.first), recording.last)
    const part = Math.max(
      recording.parts.findLastIndex((it) => it <= seconds),
      0,
    )
    const jump = ++this.#jumps
    this.#isJumping = true
    this.#seconds = seconds
    let samples: readonly Sample[]
    try {
      samples = await this.#load(part)
    } catch (error) {
      if (jump === this.#jumps) this.#fail(error)
      return
    }
    // The user may have gone on in the meantime.
    if (jump !== this.#jumps) return
    this.#isJumping = false
    this.#ticked = this.#now

    // Changes from before this part are in the model already.
    const start = samples[0]?.seconds ?? 0
    this.#changes = recording.changes.filter((it) => it.seconds < start).length
    this.#activities = 0
    this.#place = { part, sample: -1 }
    this.#store.replay({ type: 'model', ...this.#modelAfter(this.#changes) }, this.#ticked)
    this.#show(this.#samplesUntil(seconds))
  }

  /** In milliseconds. */
  get #now(): number {
    return this.#filmTime?.() ?? performance.now()
  }

  #tick(): void {
    if (this.#filmTime) return
    const now = performance.now()
    const passed = (now - this.#ticked) / 1000
    this.#ticked = now
    this.#pass(passed)
  }

  /** Goes on by so many seconds of the clock that it follows. */
  #pass(passed: number): void {
    const recording = this.#recording
    if (!recording) return
    const speed = speedOf(this.#mode)
    if (speed === 0 || this.#isJumping) return
    // It waits where the next part is not there yet, rather than leaving something out.
    for (let ahead = 0; ahead <= PARTS_AHEAD; ahead += 1) {
      const part = this.#place.part + ahead
      if (part >= recording.parts.length) break
      // Also one that is there already: what was used last is kept.
      this.#load(part).catch((error: unknown) => {
        this.#fail(error)
      })
    }
    this.#seconds = Math.min(this.#seconds + passed * speed, this.#lastLoaded(), recording.last)
    const isOver = this.#seconds >= recording.last
    if (isOver) this.#mode = { type: 'paused' }
    const samples = this.#samplesUntil(this.#seconds)
    if (samples.length > 0 || isOver) this.#show(samples)
  }

  /** How far it can go with the parts that are there. */
  #lastLoaded(): number {
    const parts = this.#recording?.parts ?? []
    let { part } = this.#place
    while (this.#loaded.has(part + 1)) part += 1
    return parts[part + 1] ?? Infinity
  }

  /** The samples that are not shown yet, up to this time. */
  #samplesUntil(seconds: number): Sample[] {
    const samples: Sample[] = []
    for (;;) {
      const { part, sample } = this.#place
      const isAtEnd = sample + 1 >= (this.#loaded.get(part)?.length ?? Infinity)
      const next = isAtEnd ? { part: part + 1, sample: 0 } : { part, sample: sample + 1 }
      const found = this.#loaded.get(next.part)?.[next.sample]
      if (!found || found.seconds > seconds) return samples
      samples.push(found)
      this.#place = next
    }
  }

  /** Shows the building after these samples, which come after what is shown now. */
  #show(samples: readonly Sample[]): void {
    const recording = this.#recording
    const { building } = this.#store
    if (!recording) return
    const last = samples.at(-1)
    const now = last ?? (this.#store.status === 'replay' ? building : undefined)
    if (!now) return

    const points = new Map<PointId, PointValues>()
    const flows = new Map<string, Flow>()
    const electricity = new Map<string, ElectricFlow>()
    let changes: ModelChanges | undefined
    samples.forEach((sample, index) => {
      // The last sample can be at the same time as the one before it, when the clock was paused.
      const isBeforeSame = samples[index + 1]?.seconds === sample.seconds
      const from = this.#changes
      while (!isBeforeSame && isDue(recording.changes[this.#changes], sample)) this.#changes += 1
      for (const { model } of recording.changes.slice(from, this.#changes)) {
        changes = { ...changes, ...model }
        const left = model.points && new Set(model.points.map(({ id }) => id))
        for (const id of points.keys()) if (left && !left.has(id)) points.delete(id)
        // With a change of the model come all flows.
        flows.clear()
        electricity.clear()
      }
      // After the changes, because equipment that has come back has its values here.
      for (const [point, values] of Object.entries(sample.points)) points.set(point, values)
      for (const [id, flow] of Object.entries(sample.flows ?? {})) flows.set(id, flow)
      for (const [id, flow] of Object.entries(sample.electricity ?? {})) electricity.set(id, flow)
    })
    const activity: ActivityEntry[] = []
    if (last) {
      while (isDue(recording.activity[this.#activities], last)) {
        activity.push(...(recording.activity[this.#activities]?.entries ?? []))
        this.#activities += 1
      }
    }

    const tripped = last ? last.tripped : [...(building?.tripped ?? [])]
    const withoutPower = last ? last.without_power : [...(building?.withoutPower ?? [])]
    const speed = speedOf(this.#mode)
    const message: StateMessage = {
      type: 'state',
      time: now.time,
      seconds: now.seconds,
      weather: now.weather,
      programs: [...now.programs],
      silent: now.silent,
      ...(now.equipment_problems && { equipment_problems: now.equipment_problems }),
      ...(now.refrigerant_circuits && { refrigerant_circuits: now.refrigerant_circuits }),
      ...(now.frost && { frost: now.frost }),
      ...(now.cases && { cases: now.cases }),
      // Without a new sample they are as they were.
      ...(last?.room_temperatures && { room_temperatures: last.room_temperatures }),
      ...(last?.people_in_rooms && { people_in_rooms: last.people_in_rooms }),
      mode: this.#mode,
      true_speed: speed,
      held_by: [],
      can_undo: false,
      // It is about the building that runs, and not about the one in the recording.
      has_unsaved_changes: false,
      points: Object.fromEntries(points),
      ...(flows.size > 0 && { flows: Object.fromEntries(flows) }),
      ...(electricity.size > 0 && { electricity: Object.fromEntries(electricity) }),
      ...(tripped && { tripped }),
      ...(withoutPower && { without_power: withoutPower }),
      ...(changes && { model: changes }),
      activity,
    }
    const between = speed === 0 ? 0 : (recording.interval / speed) * 1000
    const longestMove = Math.min(Math.max(between, SHORTEST_LONGEST_MOVE), LONGEST_MOVE)
    this.#store.replay(message, this.#now, longestMove)
  }

  #modelAfter(changes: number): Model {
    const known = this.#models[changes]
    if (known) return known
    const model = {
      ...this.#modelAfter(changes - 1),
      ...this.#recording?.changes[changes - 1]?.model,
    }
    this.#models[changes] = model
    return model
  }

  /** Gives the samples of a part, and asks the core for them if they are not there yet. */
  #load(part: number): Promise<readonly Sample[]> {
    const known = this.#parts.get(part)
    this.#parts.delete(part)
    const samples = known ?? this.#read(part)
    this.#parts.set(part, samples)
    const oldest = this.#parts.keys().next().value
    if (this.#parts.size > KEPT_PARTS && oldest !== undefined) {
      this.#parts.delete(oldest)
      this.#loaded.delete(oldest)
    }
    return samples
  }

  async #read(part: number): Promise<readonly Sample[]> {
    const recording = this.#recording
    if (!recording) throw new Error('it is closed')
    const { file } = recording
    const outcome = await this.#store.commands.send({ type: 'read-recording', file, part })
    if (!outcome.accepted) throw new Error(outcome.reason)
    if (outcome.about?.type !== 'recording-part') throw new Error('it was not read')
    const { samples } = outcome.about
    if (this.#recording === recording && this.#parts.has(part)) this.#loaded.set(part, samples)
    return samples
  }

  #fail(error: unknown): void {
    // When the building is gone, the page says so itself.
    if (!this.#recording) return
    this.close()
    this.failed(reasonOf(error))
  }

  #forget(): void {
    clearInterval(this.#timer)
    this.#timer = undefined
    this.#recording = undefined
    this.#liveMode = undefined
    this.#models = []
    this.#parts.clear()
    this.#loaded.clear()
    this.#jumps += 1
    this.#isJumping = false
  }
}

const isDue = (it: { seconds: number } | undefined, { seconds }: Sample): boolean =>
  it !== undefined && it.seconds <= seconds

/** A clock that has just taken one step stands still. The same order would take another one. */
const modeToGoOnWith = (mode: ClockMode | undefined): ClockMode | undefined =>
  mode?.type === 'step' ? { type: 'paused' } : mode

function speedOf(mode: ClockMode): number {
  if (mode.type === 'live') return 1
  return mode.type === 'fast' ? mode.speed : 0
}

const reasonOf = (error: unknown): string =>
  error instanceof Error ? error.message : String(error)

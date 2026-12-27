import type {
  AddressList,
  Alarm,
  Certificate,
  ClientMessage,
  Command,
  Control,
  DeviceState,
  PointId,
  PointState,
  Project,
  Request,
  ServerMessage,
  State,
} from '../../../shared/bms-api'

export type Status =
  /** The BMS starts, or has not said what it knows yet. */
  | 'starting'
  | 'running'
  /** The BMS has ended. `known` is what it knew last. */
  | 'stopped'
  /** The BMS could not start. */
  | 'failed'
  /** The building has no BMS. */
  | 'absent'

/** All that the BMS knows. It can differ from what the building is really like. */
export interface Known {
  readonly project: Project
  /** The time of the last reading. `null` before the first one. */
  readonly time: number | null
  readonly devices: Readonly<Record<string, DeviceState>>
  readonly points: Readonly<Record<PointId, PointState>>
  /** `undefined` when the BMS only reads. */
  readonly control: Control | undefined
  /** The oldest first. */
  readonly alarms: readonly Alarm[]
  /** The last requests on the network, with their answers, the oldest first. */
  readonly requests: readonly Request[]
}

/** Stored values of one point, the oldest first. */
export interface Stored {
  readonly times_ms: readonly number[]
  readonly values: readonly number[]
}

/**
 * What came of a command. A refused one has changed nothing, and `reason` is for the user. A server
 * with an `untrusted` certificate was not asked for more.
 */
export type Outcome =
  | { accepted: true; stored?: Stored; found?: readonly AddressList[]; untrusted?: Certificate }
  | { accepted: false; reason: string }

/** How far back the trends go: 24 hours. */
const TREND_SPAN = 24 * 3600 * 1000

/**
 * How many of the last requests are kept, as many as the BMS keeps. One round through all devices of
 * a large building must fit, or those that are read first are never seen.
 */
const KEPT_REQUESTS = 200

const NOT_RUNNING: Outcome = { accepted: false, reason: 'the BMS is not running' }

/** What the BMS tells the page. Its screens show this and nothing else. */
export class BmsFeed {
  #status: Status = 'starting'
  #known: Known | undefined
  /** What was read last from the stored values of each point. */
  readonly #trends = new Map<PointId, Stored>()
  /** Of a BMS that has just started, until it says what it knows. */
  #project: Project | undefined
  readonly #addresses = new Set<string>()
  /** Counts the starts, so that nothing comes from a BMS that has been replaced. */
  #start = 0
  #send: ((message: ClientMessage) => void) | undefined
  #lastId = 0
  readonly #waiting = new Map<number, (outcome: Outcome) => void>()
  readonly #listeners = new Set<() => void>()

  get status(): Status {
    return this.#status
  }

  /** `undefined` until a BMS has said something for the first time. */
  get known(): Known | undefined {
    return this.#known
  }

  /**
   * Where the requests of the BMS came from, also of one that has stopped. The devices know it by
   * these addresses only, like any other program on the network.
   */
  get addresses(): ReadonlySet<string> {
    return this.#addresses
  }

  /** How many alarms nobody has acknowledged. */
  get openAlarms(): number {
    return this.#known?.alarms.filter(({ state }) => state !== 'acknowledged').length ?? 0
  }

  /**
   * The last 24 hours of a point, as `loadTrend` read them last. It stays when the BMS stops.
   * `undefined` when they were not read yet.
   */
  trend(point: PointId): Stored | undefined {
    return this.#trends.get(point)
  }

  /** Reads the stored values of a point for `trend`. */
  async loadTrend(point: PointId): Promise<void> {
    const start = this.#start
    const time = this.#known?.time
    if (time == null) return
    const outcome = await this.send({ type: 'get-trend', point, from_ms: time - TREND_SPAN })
    if (outcome.accepted && outcome.stored && start === this.#start) {
      this.#trends.set(point, outcome.stored)
    }
  }

  /** Reads the stored values of all points, to have them when the BMS has stopped. */
  async loadAllTrends(): Promise<void> {
    const points = this.#known?.project.trends?.points ?? []
    await Promise.all(points.map((point) => this.loadTrend(point)))
  }

  /** Calls `listener` after each change, up to 20 times a second. Gives back how to stop that. */
  subscribe(listener: () => void): () => void {
    this.#listeners.add(listener)
    return () => this.#listeners.delete(listener)
  }

  /** Sends a command. It never fails: a refusal is an outcome too, also when the BMS is gone. */
  send(command: Command): Promise<Outcome> {
    const send = this.#send
    if (!send) return Promise.resolve(NOT_RUNNING)
    const id = ++this.#lastId
    return new Promise((resolve) => {
      this.#waiting.set(id, resolve)
      send({ id, command })
    })
  }

  /** A new BMS starts. Gives how to ask whether it is still the newest one. */
  starting(): () => boolean {
    const start = ++this.#start
    this.#disconnect()
    this.#setStatus('starting')
    return () => start === this.#start
  }

  /** From now on, commands go out through `send`. */
  connected(send: (message: ClientMessage) => void): void {
    this.#send = send
  }

  /** The BMS has ended, could not start, or does not exist. */
  ended(status: 'stopped' | 'failed' | 'absent'): void {
    this.#disconnect()
    this.#setStatus(status)
  }

  /** Nobody is left to answer the commands that still wait. */
  #disconnect(): void {
    this.#send = undefined
    for (const resolve of this.#waiting.values()) resolve(NOT_RUNNING)
    this.#waiting.clear()
  }

  /** Takes in a message of the BMS. */
  receive(message: ServerMessage): void {
    switch (message.type) {
      case 'project': {
        const { type, ...project } = message
        this.#project = project
        return
      }
      case 'state':
        for (const { from } of message.requests) if (from) this.#addresses.add(from)
        this.#known = this.#next(message)
        this.#setStatus('running')
        return
      case 'accepted':
        this.#answered(message.id, { accepted: true })
        return
      case 'refused':
        this.#answered(message.id, { accepted: false, reason: message.reason })
        return
      case 'trend':
        this.#answered(message.id, { accepted: true, stored: message })
        return
      case 'found':
        this.#answered(message.id, { accepted: true, found: message.devices })
        return
      case 'untrusted':
        this.#answered(message.id, { accepted: true, untrusted: message.certificate })
    }
  }

  #next({ time_ms: time, devices, points, control, alarms, requests: added }: State): Known {
    const project = this.#project
    if (project) {
      // The first state of a BMS has everything. What another one knew does not count any more.
      this.#project = undefined
      this.#trends.clear()
      const requests = added.slice(-KEPT_REQUESTS)
      return { project, time, devices, points, control, alarms: alarms ?? [], requests }
    }
    const old = this.#known
    if (!old) throw new Error('The BMS sent a state before its project')
    return {
      project: old.project,
      time,
      devices: { ...old.devices, ...devices },
      points: { ...old.points, ...points },
      control: control ?? old.control,
      alarms: alarms ?? old.alarms,
      requests: added.length > 0 ? [...old.requests, ...added].slice(-KEPT_REQUESTS) : old.requests,
    }
  }

  #answered(id: number, outcome: Outcome): void {
    this.#waiting.get(id)?.(outcome)
    this.#waiting.delete(id)
  }

  #setStatus(status: Status): void {
    this.#status = status
    for (const listener of this.#listeners) listener()
  }
}

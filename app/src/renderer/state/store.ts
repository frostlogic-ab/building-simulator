import type { Model, PointId, ServerMessage } from '../../shared/api'
import { firstMoment, momentGoneBackTo, nextMoment, withBms, type Building } from './building'
import { Commands } from './commands'
import { Smoothing } from './smoothing'

export type Status =
  /** The core starts, or has not sent the building yet. */
  | 'starting'
  | 'running'
  /** The core ended while it ran. `building` is still the last moment. */
  | 'stopped'
  /** The core could not start. */
  | 'failed'
  /** A recording is played. `building` is a moment of it, and nothing can change it. */
  | 'replay'

/** A message that tells of the building itself. */
export type BuildingMessage = Extract<ServerMessage, { type: 'model' | 'state' }>

/** The building as one teller has told it: the core, or a recording. */
class Told {
  model: Model | undefined
  building: Building | undefined
  smoothing = new Smoothing()
  /** The addresses that the BMS has written from. */
  bms: ReadonlySet<string>

  constructor(bms: ReadonlySet<string> = new Set()) {
    this.bms = bms
  }

  take(message: BuildingMessage, now: number, longestMove?: number): void {
    if (message.type === 'model') {
      // Whatever was told before does not count any more.
      const { type, ...model } = message
      this.model = model
      this.building = undefined
      this.smoothing = new Smoothing()
      return
    }
    if (this.building && message.went_back) {
      this.building = momentGoneBackTo(this.building, message)
      // Nothing moves from where it was in a time that does not count any more.
      this.smoothing = new Smoothing()
    } else if (this.building) this.building = nextMoment(this.building, message)
    else if (this.model) this.building = firstMoment(this.model, message)
    else throw new Error('A state came before the model')
    this.building = withBms(this.building, this.bms)
    this.smoothing.update(this.building, now, longestMove)
  }
}

/**
 * What the page knows of the building. Everything that it shows comes from here, whether the building
 * runs or a recording is played.
 */
export class Store {
  readonly commands = new Commands()
  readonly #live = new Told()
  #replay: Told | undefined
  #status: Exclude<Status, 'replay'> = 'starting'
  #past = 0
  #pasts = 0
  readonly #listeners = new Set<() => void>()

  get status(): Status {
    return this.#replay ? 'replay' : this.#status
  }

  /** The newest values, for panels. `undefined` until the core has sent the first ones. */
  get building(): Building | undefined {
    return this.#shown.building
  }

  /** The building that runs, also while a recording is shown. */
  get live(): Building | undefined {
    return this.#live.building
  }

  /**
   * The address of this computer at which others on the local network can connect to the devices.
   * It is of the building that runs, also while a recording is shown.
   */
  get openOn(): string | undefined {
    return this.#status === 'running' ? this.live?.open_on : undefined
  }

  /**
   * Another number when what was shown before is not the past of what is shown now: after a jump in a
   * recording. It is 0 for the building that runs.
   */
  get past(): number {
    return this.#past
  }

  /**
   * A true number for the 3D view at the time `now` of `performance.now()`. It moves evenly between
   * two messages, so it is up to one message behind `building`.
   */
  smoothed(point: PointId, now: number): number | undefined {
    return this.#shown.smoothing.at(point, now)
  }

  /** Calls `listener` after each change, about 20 times a second. Gives back how to stop that. */
  subscribe(listener: () => void): () => void {
    this.#listeners.add(listener)
    return () => this.#listeners.delete(listener)
  }

  /** Without a building, there is nobody to read a recording either. */
  setStatus(status: Exclude<Status, 'running' | 'replay'>): void {
    this.#status = status
    this.#showLive()
  }

  /**
   * The BMS says that it writes from `addresses`. That can come after the core has told of a write,
   * so it also counts for what is told already.
   */
  knowBms(addresses: ReadonlySet<string>): void {
    const live = this.#live
    if (addresses.size === live.bms.size) return
    live.bms = new Set(addresses)
    if (!live.building) return
    const building = withBms(live.building, live.bms)
    if (building === live.building) return
    live.building = building
    if (!this.#replay) this.#tell()
  }

  /** Takes in a message of the core that came at the time `now`. */
  receive(message: ServerMessage, now: number): void {
    switch (message.type) {
      case 'model':
        this.#live.take(message, now)
        return
      case 'state':
        this.#live.take(message, now)
        this.#status = 'running'
        if (!this.#replay) this.#tell()
        return
      case 'accepted':
        this.commands.answered(message.id, { accepted: true })
        return
      case 'refused':
        this.commands.answered(message.id, { accepted: false, reason: message.reason })
        return
      case 'address-file':
        this.commands.answered(message.id, { accepted: true, text: message.text })
        return
      case 'network-interfaces':
        this.commands.answered(message.id, { accepted: true, interfaces: message.interfaces })
        return
      case 'connection-points':
        this.commands.answered(message.id, { accepted: true, ports: message.ports })
        return
      case 'recordings':
      case 'recording':
      case 'recording-part':
        this.commands.answered(message.id, { accepted: true, about: message })
    }
  }

  /**
   * Shows a recording from now on, in place of the building that runs. `bms` has the addresses that
   * the BMS wrote from in it. The first two messages must follow at once: a model and a state.
   */
  startReplay(bms: ReadonlySet<string>): void {
    this.#replay = new Told(bms)
    this.commands.isReadOnly = true
  }

  /**
   * Takes in a message from a recording. A model begins anew, as after a jump. `longestMove` is how
   * long the 3D view may take to the new values, in milliseconds.
   */
  replay(message: BuildingMessage, now: number, longestMove?: number): void {
    if (!this.#replay) return
    this.#replay.take(message, now, longestMove)
    if (message.type === 'model') this.#past = ++this.#pasts
    else this.#tell()
  }

  /** Shows the building that runs again. */
  endReplay(): void {
    if (this.#replay) this.#showLive()
  }

  get #shown(): Told {
    return this.#replay ?? this.#live
  }

  #showLive(): void {
    this.#replay = undefined
    this.#past = 0
    this.commands.isReadOnly = false
    this.#tell()
  }

  #tell(): void {
    for (const listener of this.#listeners) listener()
  }
}

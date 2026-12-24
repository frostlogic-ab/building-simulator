import type { Model, PointId, ServerMessage } from '../../shared/api'
import { firstMoment, nextMoment, type Building } from './building'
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

/** What the page knows of the building. Everything that it shows comes from here. */
export class Store {
  readonly commands = new Commands()
  #smoothing = new Smoothing()
  #model: Model | undefined
  #building: Building | undefined
  #status: Status = 'starting'
  readonly #listeners = new Set<() => void>()

  get status(): Status {
    return this.#status
  }

  /** The newest values, for panels. `undefined` until the core has sent the first ones. */
  get building(): Building | undefined {
    return this.#building
  }

  /**
   * A true number for the 3D view at the time `now` of `performance.now()`. It moves evenly between
   * two messages, so it is up to one message behind `building`.
   */
  smoothed(point: PointId, now: number): number | undefined {
    return this.#smoothing.at(point, now)
  }

  /** Calls `listener` after each change, about 20 times a second. Gives back how to stop that. */
  subscribe(listener: () => void): () => void {
    this.#listeners.add(listener)
    return () => this.#listeners.delete(listener)
  }

  setStatus(status: Exclude<Status, 'running'>): void {
    this.#status = status
    this.#tell()
  }

  /** Takes in a message of the core that came at the time `now`. */
  receive(message: ServerMessage, now: number): void {
    switch (message.type) {
      case 'model': {
        // A core that has just started. Nothing of the one before it counts any more.
        const { type, ...model } = message
        this.#model = model
        this.#building = undefined
        this.#smoothing = new Smoothing()
        return
      }
      case 'state':
        if (this.#building) this.#building = nextMoment(this.#building, message)
        else if (this.#model) this.#building = firstMoment(this.#model, message)
        else throw new Error('The core sent a state before the model')
        this.#smoothing.update(this.#building, now)
        this.#status = 'running'
        this.#tell()
        return
      case 'accepted':
        this.commands.answered(message.id, { accepted: true })
        return
      case 'refused':
        this.commands.answered(message.id, { accepted: false, reason: message.reason })
        return
      case 'address-file':
        this.commands.answered(message.id, { accepted: true, text: message.text })
    }
  }

  #tell(): void {
    for (const listener of this.#listeners) listener()
  }
}

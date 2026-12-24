import type { ClientMessage, Command } from '../../shared/api'

/**
 * What came of a command. A refused one has changed nothing, and `reason` is for the user. `text` is
 * the file that was asked for.
 */
export type Outcome = { accepted: true; text?: string } | { accepted: false; reason: string }

const NOT_RUNNING: Outcome = { accepted: false, reason: 'the building is not running' }

/** Sends commands to the core, and tells who sent one what came of it. */
export class Commands {
  #send: ((message: ClientMessage) => void) | undefined
  #lastId = 0
  readonly #waiting = new Map<number, (outcome: Outcome) => void>()

  /** It never fails: a refusal is an outcome too, also when the core is gone. */
  send(command: Command): Promise<Outcome> {
    const send = this.#send
    if (!send) return Promise.resolve(NOT_RUNNING)
    const id = ++this.#lastId
    return new Promise((resolve) => {
      this.#waiting.set(id, resolve)
      send({ id, command })
    })
  }

  /** From now on, commands go out through `send`. */
  connected(send: (message: ClientMessage) => void): void {
    this.#send = send
  }

  /** Nobody is left to answer the commands that still wait. */
  disconnected(): void {
    this.#send = undefined
    for (const resolve of this.#waiting.values()) resolve(NOT_RUNNING)
    this.#waiting.clear()
  }

  /** Takes in the answer of the core to the command with this id. */
  answered(id: number, outcome: Outcome): void {
    this.#waiting.get(id)?.(outcome)
    this.#waiting.delete(id)
  }
}

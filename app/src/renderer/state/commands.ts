import type {
  ClientMessage,
  Command,
  NetworkInterface,
  PortPoints,
  ServerMessage,
} from '../../shared/api'

/** What the core tells about recordings when it is asked. */
export type AboutRecordings = Extract<
  ServerMessage,
  { type: 'recordings' | 'recording' | 'recording-part' }
>

/**
 * What came of a command. A refused one has changed nothing, and `reason` is for the user. `text` is
 * the file that was asked for, `about` what was asked about recordings, `interfaces` the network
 * cards, and `ports` what equipment can be connected to.
 */
export type Outcome =
  | {
      accepted: true
      text?: string
      about?: AboutRecordings
      interfaces?: readonly NetworkInterface[]
      ports?: readonly PortPoints[]
    }
  | { accepted: false; reason: string }

const NOT_RUNNING: Outcome = { accepted: false, reason: 'the building is not running' }
const IS_RECORDING: Outcome = {
  accepted: false,
  reason: 'this is a recording, and what is in it cannot be changed',
}

/**
 * Those that change nothing in the building. The shots of the film view only show it, and whoever
 * sees that the network is open must be able to close it at once.
 */
const HARMLESS: readonly Command['type'][] = [
  'list-recordings',
  'open-recording',
  'read-recording',
  'set-film',
  'close-network',
]

/** Sends commands to the core, and tells who sent one what came of it. */
export class Commands {
  #send: ((message: ClientMessage) => void) | undefined
  #lastId = 0
  readonly #waiting = new Map<number, (outcome: Outcome) => void>()
  /**
   * While a recording is shown, nobody may change the building that runs behind it: they would not
   * see what they do.
   */
  isReadOnly = false

  /** It never fails: a refusal is an outcome too, also when the core is gone. */
  send(command: Command): Promise<Outcome> {
    const send = this.#send
    if (!send) return Promise.resolve(NOT_RUNNING)
    if (this.isReadOnly && !HARMLESS.includes(command.type)) return Promise.resolve(IS_RECORDING)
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

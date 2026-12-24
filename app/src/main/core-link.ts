import { execFile } from 'node:child_process'
import type { CoreAddress } from '../preload/api'
import { SUBPROTOCOL, type Command, type ServerMessage } from '../shared/api'

/** How long the core may take to say what runs in it, in milliseconds. */
const TIME_TO_TELL = 5000

/** The core, for one task of the main process. The page has a connection of its own. */
export interface CoreLink {
  /** The name of the building. */
  readonly name: string
  /** The simulated time, for example `2026-01-12T12:00:00`. */
  readonly time: string
  readonly hasUnsavedChanges: boolean
  /** Settles when the core has done it. The error says why it refused. */
  readonly send: (command: Command) => Promise<void>
}

/** Connects to the core at `address` for as long as `task` takes. */
export async function withCore<Result>(
  { port, key }: CoreAddress,
  task: (core: CoreLink) => Promise<Result>,
): Promise<Result> {
  const socket = new WebSocket(`ws://127.0.0.1:${String(port)}`, [SUBPROTOCOL, key])
  const answers = new Map<number, { done: () => void; refused: (reason: Error) => void }>()
  let name = ''
  try {
    const ended = new Promise<never>((_, reject) => {
      socket.addEventListener('close', () => {
        reject(new Error('The building does not run.'))
      })
    })
    // It also ends after the task, when nobody waits for it.
    ended.catch(() => undefined)
    // The first two messages are the model and the state.
    const state = new Promise<{ time: string; hasUnsavedChanges: boolean }>((resolve, reject) => {
      const timer = setTimeout(() => {
        reject(new Error('The building does not answer.'))
      }, TIME_TO_TELL)
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data as string) as ServerMessage
        if (message.type === 'model') name = message.name
        if (message.type === 'state') {
          clearTimeout(timer)
          resolve({ time: message.time, hasUnsavedChanges: message.has_unsaved_changes })
        }
        if (message.type === 'accepted') answers.get(message.id)?.done()
        if (message.type === 'refused') {
          answers.get(message.id)?.refused(new Error(sentence(message.reason)))
        }
      })
      socket.addEventListener('close', () => {
        clearTimeout(timer)
      })
    })
    const send = (command: Command) => {
      const id = answers.size + 1
      const answer = new Promise<void>((done, refused) => answers.set(id, { done, refused }))
      socket.send(JSON.stringify({ id, command }))
      return Promise.race([answer, ended])
    }
    const now = await Promise.race([state, ended])
    return await task({ name, ...now, send })
  } finally {
    socket.close()
  }
}

/**
 * Asks the core at `program` whether it can run a building. `options` are the same as for `serve`.
 * The error says what is wrong with the building, or with the moment.
 */
export function checkBuilding(program: string, options: readonly string[]): Promise<void> {
  return new Promise((resolve, reject) => {
    execFile(program, ['check', ...options], { windowsHide: true }, (error, output, errors) => {
      if (error) reject(new Error(errors.trim() || output.trim() || error.message))
      else resolve()
    })
  })
}

/** The core gives its reasons in the middle of a sentence. */
function sentence(reason: string): string {
  return `${reason.charAt(0).toUpperCase()}${reason.slice(1)}.`
}

// The script that records messages for the tests also uses this file, without Electron.
import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import type { CoreAddress } from '../preload/api'

/**
 * How long the core may take to end by itself, in milliseconds. It gives each program of the user
 * 3 seconds to stop and 3 more to end, and must be there to end one that does not.
 */
const TIME_TO_END = 8000

/** How much of its error messages is kept, in characters. */
const KEPT_ERRORS = 4000

type ProgramName = 'bsim-core' | 'bsim-bms'

const fileOf = (name: ProgramName) => (process.platform === 'win32' ? `${name}.exe` : name)

/** Where `cargo build` puts a program. `root` is the folder of the repository. */
export function builtProgram(root: string, name: ProgramName): string {
  return join(root, 'target/debug', fileOf(name))
}

/** Where a program is in the packaged app. `resources` is its `process.resourcesPath`. */
export function packedProgram(resources: string, name: ProgramName): string {
  return join(resources, 'bin', fileOf(name))
}

/** Runs `bsim-core serve`, at most one at a time. */
export class CoreProcess {
  readonly #program: string
  readonly #options: readonly string[]
  readonly #whenMissing: string
  #child: ChildProcessWithoutNullStreams | undefined
  /** Settles when the core is gone. */
  #ended: Promise<void> = Promise.resolve()
  #address: Promise<CoreAddress> | undefined
  #port: number | undefined

  /**
   * `options` come after `serve`: the folder of the building, and what else it should know.
   * `whenMissing` tells the user what to do when `program` is not there.
   */
  constructor(
    program: string,
    options: readonly string[],
    whenMissing = 'Run "cargo build" to build it.',
  ) {
    this.#program = program
    this.#options = options
    this.#whenMissing = whenMissing
  }

  /** The port of the core that runs now. */
  get port(): number | undefined {
    return this.#port
  }

  get isRunning(): boolean {
    return this.#child !== undefined
  }

  /** Starts the core unless it runs already. The error says why it could not start. */
  start(): Promise<CoreAddress> {
    if (this.#address) return this.#address
    const address = this.#launch()
    this.#address = address
    // The next try must be a new one.
    address.catch(() => {
      if (this.#address === address) this.#address = undefined
    })
    return address
  }

  /** Starts a new core, also when the old one still runs. */
  async restart(): Promise<CoreAddress> {
    await this.stop()
    return this.start()
  }

  /**
   * Lets the program with this fingerprint run the equipment. The core remembers it. This is not in
   * the local API, so that nothing else that reaches the core can allow a program.
   */
  allowProgram(equipment: string, fingerprint: string): void {
    const message = { type: 'allow-program', equipment, fingerprint }
    this.#child?.stdin.write(`${JSON.stringify(message)}\n`)
  }

  /** Waits until the core is gone. */
  async stop(): Promise<void> {
    const child = this.#child
    if (!child) return
    // The core ends when its standard input is closed. That also happens when the app crashes.
    child.stdin.end()
    const timer = setTimeout(() => child.kill('SIGKILL'), TIME_TO_END)
    await this.#ended
    clearTimeout(timer)
  }

  async #launch(): Promise<CoreAddress> {
    if (!existsSync(this.#program)) {
      throw new Error(`${this.#program} is missing. ${this.#whenMissing}`)
    }
    const key = randomBytes(32).toString('base64url')
    const child = spawn(this.#program, ['serve', ...this.#options], { windowsHide: true })
    this.#child = child

    this.#ended = new Promise((resolve) => {
      const forget = () => {
        resolve()
        // Another one may run already.
        if (this.#child !== child) return
        this.#child = undefined
        this.#address = undefined
        this.#port = undefined
      }
      child.on('exit', forget)
      // Without `exit` when the system could not start it.
      child.on('error', forget)
    })

    let errors = ''
    child.stderr.setEncoding('utf8').on('data', (text: string) => {
      process.stderr.write(text)
      errors = (errors + text).slice(-KEPT_ERRORS)
    })

    return new Promise((resolve, reject) => {
      child.on('error', (error) => {
        errors += error.message
      })
      // After `exit`, when all of its error messages have come. Does nothing when the core had started.
      child.on('close', (code, signal) => {
        reject(
          new Error(errors.trim() || `The core ended with ${signal ?? `code ${String(code)}`}`),
        )
      })
      // The first line is the port. The rest is read too, so that the core never waits for it.
      createInterface(child.stdout).once('line', (line) => {
        const port = Number(line)
        this.#port = port
        resolve({ port, key })
      })
      // The core may end before it has read the key. Then `close` says why.
      child.stdin.on('error', () => undefined)
      child.stdin.write(`${key}\n`)
    })
  }
}

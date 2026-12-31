// The script that records messages for the tests also uses this file, without Electron.
import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'
import type { BmsDevice, CoreAddress } from '../preload/api'

/** How long a program may take to end by itself, in milliseconds. */
const TIME_TO_END = 3000

/**
 * The same for the core. It gives each program of the user 3 seconds to stop and 3 more to end, and
 * must be there to end one that does not.
 */
const TIME_FOR_CORE_TO_END = 8000

/** How much of its error messages is kept, in characters. */
const KEPT_ERRORS = 4000

/** How many of the lines that it prints are kept. */
const KEPT_LINES = 1000

/** How long the core may take to say where its devices are, in milliseconds. */
const TIME_TO_TELL = 2000

type ProgramName = 'bsim-core' | 'bsim-bms'

const fileOf = (name: ProgramName) => (process.platform === 'win32' ? `${name}.exe` : name)

/**
 * Where `cargo build` puts a program. `root` is the folder of the repository. With `BSIM_RELEASE=1` it
 * is the one of `cargo build --release`, which is as fast as that in the packaged app.
 */
export function builtProgram(root: string, name: ProgramName): string {
  const folder = process.env['BSIM_RELEASE'] === '1' ? 'target/release' : 'target/debug'
  return join(root, folder, fileOf(name))
}

/** Where a program is in the packaged app. `resources` is its `process.resourcesPath`. */
export function packedProgram(resources: string, name: ProgramName): string {
  return join(resources, 'bin', fileOf(name))
}

/** What a program is started with. */
export interface Launch {
  readonly options: readonly string[]
  /** The lines that it reads first. One of them is the key for the page. */
  readonly input: readonly string[]
}

/** Runs a program with a local API, at most one at a time. */
export abstract class LocalProgram {
  readonly #program: string
  readonly #whenMissing: string
  /** The first lines that it has printed. */
  #lines: string[] = []
  #child: ChildProcessWithoutNullStreams | undefined
  /** Settles when the program is gone. */
  #ended: Promise<void> = Promise.resolve()
  #address: Promise<CoreAddress> | undefined
  #port: number | undefined
  protected readonly timeToEnd: number = TIME_TO_END
  /** The one that was asked to end. */
  #stopping: ChildProcessWithoutNullStreams | undefined
  readonly #failed: ((reason: string) => void) | undefined

  /**
   * `failed` hears why a program that had started has ended, unless it was asked to. `whenMissing`
   * tells the user what to do when `program` is not there.
   */
  constructor(
    program: string,
    failed?: (reason: string) => void,
    whenMissing = 'Run "cargo build" to build it.',
  ) {
    this.#program = program
    this.#failed = failed
    this.#whenMissing = whenMissing
  }

  /** `key` is the one for the page. */
  protected abstract prepare(key: string): Launch

  /** Settles when the program that runs now is gone, or at once if there is none. */
  get ended(): Promise<void> {
    return this.#ended
  }

  protected get lines(): readonly string[] {
    return this.#lines
  }

  /** The port of the program that runs now. */
  get port(): number | undefined {
    return this.#port
  }

  get isRunning(): boolean {
    return this.#child !== undefined
  }

  /** Starts the program unless it runs already. The error says why it could not start. */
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

  /** Starts a new program, also when the old one still runs. */
  async restart(): Promise<CoreAddress> {
    await this.stop()
    return this.start()
  }

  /** Writes a line to the program that runs now, if there is one. */
  protected tell(line: string): void {
    this.#child?.stdin.write(`${line}\n`)
  }

  /** Waits until the program is gone. */
  async stop(): Promise<void> {
    const child = this.#child
    if (!child) return
    this.#stopping = child
    // It ends when its standard input is closed. That also happens when the app crashes.
    child.stdin.end()
    const timer = setTimeout(() => child.kill('SIGKILL'), this.timeToEnd)
    await this.#ended
    clearTimeout(timer)
  }

  async #launch(): Promise<CoreAddress> {
    if (!existsSync(this.#program)) {
      throw new Error(`${this.#program} is missing. ${this.#whenMissing}`)
    }
    const key = newKey()
    const { options, input } = this.prepare(key)
    const child = spawn(this.#program, options, { windowsHide: true })
    this.#child = child
    const lines: string[] = []
    this.#lines = lines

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
      let hasStarted = false
      // After `exit`, when all of its error messages have come.
      child.on('close', (code, signal) => {
        const reason = errors.trim() || `The program ended with ${signal ?? `code ${String(code)}`}`
        if (!hasStarted) reject(new Error(reason))
        else if (this.#stopping !== child) this.#failed?.(reason)
      })
      // The first line is the port. The rest is read too, so that the program never waits for it.
      createInterface(child.stdout)
        .once('line', (line) => {
          const port = Number(line)
          this.#port = port
          hasStarted = true
          resolve({ port, key })
        })
        .on('line', (line) => {
          // Nobody needs the news that the BMS prints for as long as it runs.
          if (lines.length < KEPT_LINES) lines.push(line)
        })
      // The program may end before it has read the keys. Then `close` says why.
      child.stdin.on('error', () => undefined)
      child.stdin.write(input.map((line) => `${line}\n`).join(''))
    })
  }
}

const newKey = () => randomBytes(32).toString('base64url')

/** What the BMS needs to run a building. */
export interface ForBms {
  /** Where it gets the simulated time, and the key for that. */
  readonly time: CoreAddress
  readonly network: DevicesOnNetwork
}

/** Where a device is over one protocol. Over BACnet, the port is that of the router. */
export interface DeviceAddress {
  readonly host: string
  readonly port: number
  /** The number of a BACnet device. */
  readonly number?: number
  /** The unit number of a device behind a Modbus gateway, whose port it has. */
  readonly unit?: number
}

/** Where each device is on the network, over each protocol that it speaks. */
export class DevicesOnNetwork {
  readonly #found = new Map<string, DeviceAddress>()
  /** Where the router to the BACnet devices is. `undefined` when no device speaks that. */
  readonly router: DeviceAddress | undefined

  /** Reads lines such as `ahu-1 modbus-tcp 127.0.0.1:5021`, and leaves out all others. */
  constructor(lines: readonly string[]) {
    const pattern =
      /^(\S+) (modbus-tcp|bacnet-ip|opc-ua) ([\d.]+):(\d+)(?: device (\d+)| unit (\d+))?$/
    for (const line of lines) {
      const [, id, protocol, host = '', port, number, unit] = pattern.exec(line) ?? []
      if (!id || !protocol) continue
      const address = {
        host,
        port: Number(port),
        ...(number && { number: Number(number) }),
        ...(unit && { unit: Number(unit) }),
      }
      // A device that gets another address is there twice, and the last line counts.
      this.#found.set(`${id} ${protocol}`, address)
      if (protocol === 'bacnet-ip') this.router = address
    }
  }

  find({ id, protocol }: BmsDevice): DeviceAddress | undefined {
    return this.#found.get(`${id} ${protocol}`)
  }
}

/** Runs `bsim-core serve`, which lets a BMS follow its time. */
export class CoreProcess extends LocalProgram {
  /**
   * What comes after `serve`: the folder of the building, and what else the core should know. A change
   * counts from the next start.
   */
  options: readonly string[]
  #timeKey = ''
  protected override readonly timeToEnd = TIME_FOR_CORE_TO_END

  constructor(program: string, options: readonly string[], whenMissing?: string) {
    super(program, undefined, whenMissing)
    this.options = options
  }

  protected prepare(key: string): Launch {
    this.#timeKey = newKey()
    return {
      options: ['serve', ...this.options, '--followers'],
      input: [key, this.#timeKey],
    }
  }

  /**
   * Lets the program with this fingerprint run the equipment. The core remembers it. This is not in
   * the local API, so that nothing else that reaches the core can allow a program.
   */
  allowProgram(equipment: string, fingerprint: string): void {
    this.tell(JSON.stringify({ type: 'allow-program', equipment, fingerprint }))
  }

  /** What a BMS that knows `devices` needs. A device that the building does not have is left out. */
  async forBms(devices: readonly BmsDevice[]): Promise<ForBms> {
    const isComplete = () => {
      const network = new DevicesOnNetwork(this.lines)
      return this.lines.length > 1 && devices.every((it) => network.find(it))
    }
    // It prints them right after the port of its local API.
    const end = performance.now() + TIME_TO_TELL
    while (this.isRunning && !isComplete() && performance.now() < end) await sleep(10)
    const port = Number(this.lines[1])
    if (!this.isRunning || !port) throw new Error('The building does not run.')
    return { time: { port, key: this.#timeKey }, network: new DevicesOnNetwork(this.lines) }
  }
}

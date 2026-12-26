// Runs buildings/one-room with the real programs: bsim-core, and bsim-bms if a test wants it.

import { execFileSync } from 'node:child_process'
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { CoreProcess, LocalProgram, type Launch } from '../../app/src/main/core-process.ts'
import {
  SUBPROTOCOL,
  type ActivityEntry,
  type Command,
  type PointValues,
  type ServerMessage,
  type State,
} from '../../app/src/shared/api.ts'

export const root = join(import.meta.dirname, '../..')
export const oneRoom = join(root, 'buildings/one-room')

/** A program as `cargo build --release` makes it, which scripts/slice-1.mjs does first. */
export function program(name: 'bsim-core' | 'bsim-bms'): string {
  return join(root, 'target/release', process.platform === 'win32' ? `${name}.exe` : name)
}

/** A new folder that goes when the test process ends. */
export function temporaryFolder(): string {
  const folder = mkdtempSync(join(tmpdir(), 'bsim-slice-1-'))
  process.on('exit', () => {
    rmSync(folder, { recursive: true, force: true, maxRetries: 5 })
  })
  return folder
}

class Bms extends LocalProgram {
  readonly #project: string
  readonly #time: { port: number; key: string }

  constructor(project: string, time: { port: number; key: string }) {
    super(program('bsim-bms'))
    this.#project = project
    this.#time = time
  }

  protected prepare(key: string): Launch {
    const options = ['run', this.#project, '--follow', String(this.#time.port), '--api']
    return { options, input: [this.#time.key, key] }
  }

  /** Waits until the building does nothing without this BMS. */
  async follows(): Promise<void> {
    const end = performance.now() + 30_000
    while (!this.lines.some((line) => line.startsWith('time: from the building'))) {
      if (!this.isRunning || performance.now() > end) throw new Error('The BMS does not follow')
      await sleep(10)
    }
  }
}

export class Building {
  /** Every point, with its newest values. */
  readonly points = new Map<string, PointValues>()
  /** Everything that was changed, the oldest first. */
  readonly activity: ActivityEntry[] = []
  /** The simulated date and time. */
  time = ''
  #state: State | undefined
  /** The JSON file with the addresses of the devices, for any program. */
  readonly addresses: string
  readonly #core: CoreProcess
  #bms: Bms | undefined
  readonly #socket: WebSocket
  readonly #watchers = new Set<(state: State) => void>()
  readonly #answers = new Map<number, (refused?: string) => void>()

  private constructor(core: CoreProcess, socket: WebSocket, addresses: string) {
    this.#core = core
    this.#socket = socket
    this.addresses = addresses
    socket.addEventListener('message', ({ data }) => {
      this.#take(JSON.parse(data as string) as ServerMessage)
    })
  }

  /** Starts at the simulated time `start`, with the BMS in step. It stands still there. */
  static async start(start: string): Promise<Building> {
    const folder = join(temporaryFolder(), 'one-room')
    cpSync(oneRoom, folder, {
      recursive: true,
      filter: (path) => !path.includes(join('bms', 'data')),
    })
    const file = join(folder, 'building.json')
    const building = JSON.parse(readFileSync(file, 'utf8')) as object
    writeFileSync(file, JSON.stringify({ ...building, start }))

    // Below the ports that the system gives to anyone who asks. Another building may run here.
    const port = String(10_000 + Math.floor(Math.random() * 20_000))
    const print = (...options: string[]) =>
      execFileSync(program('bsim-core'), ['addresses', folder, '--modbus-port', port, ...options])
    print('--out', join(folder, 'bms/devices'))
    const addresses = join(folder, 'addresses.json')
    writeFileSync(addresses, print('--format', 'json'))

    const core = new CoreProcess(program('bsim-core'), [
      folder,
      ...['--modbus-port', port, '--bacnet-port', '0', '--opcua-port', '0'],
    ])
    let it: Building | undefined
    try {
      const { port: api, key } = await core.start()
      const socket = new WebSocket(`ws://127.0.0.1:${String(api)}`, [SUBPROTOCOL, key])
      it = new Building(core, socket, addresses)
      await it.until('the first state', () => true)
      await it.send({ type: 'set-mode', mode: { type: 'paused' } })
      const devices = ['ahu-1', 'room-unit-1'].map((id) => ({ id, protocol: 'modbus-tcp' }) as const)
      it.#bms = new Bms(join(folder, 'bms'), (await core.forBms(devices)).time)
      await it.#bms.start()
      await it.#bms.follows()
      return it
    } catch (error) {
      // Nobody else can stop them, and the test would wait for them for ever.
      await (it ?? core).stop()
      throw error
    }
  }

  /** Sends commands, one after the other. Fails when the core refuses one. */
  async send(...commands: Command[]): Promise<void> {
    for (const command of commands) {
      const id = this.#lastId++
      const refused = await new Promise<string | undefined>((resolve) => {
        this.#answers.set(id, resolve)
        this.#socket.send(JSON.stringify({ id, command }))
      })
      if (refused !== undefined) throw new Error(`${command.type}: ${refused}`)
    }
  }
  #lastId = 1

  /**
   * Looks at the newest state and at every one that the core sends after it, about 20 a second, until
   * `isIt`. When the building stands still, no other state may come.
   */
  until(what: string, isIt: (state: State) => boolean, seconds = 120): Promise<void> {
    return new Promise((resolve, reject) => {
      const stop = (settle: () => void) => {
        clearTimeout(timer)
        this.#watchers.delete(watch)
        this.#socket.removeEventListener('close', gone)
        settle()
      }
      const fail = (error: Error) => {
        stop(() => {
          reject(error)
        })
      }
      const watch = (state: State) => {
        try {
          if (isIt(state)) stop(resolve)
        } catch (error) {
          fail(error as Error)
        }
      }
      const gone = () => {
        fail(new Error(`The core has gone before ${what}`))
      }
      const timer = setTimeout(() => {
        fail(new Error(`This did not happen in ${String(seconds)} s: ${what}`))
      }, seconds * 1000)
      this.#watchers.add(watch)
      this.#socket.addEventListener('close', gone)
      if (this.#state) watch(this.#state)
    })
  }

  untilTime(time: string, seconds?: number): Promise<void> {
    return this.until(time, () => this.time >= time, seconds)
  }

  /** The true value of a number, or what is measured or asked for when there is none. */
  number(point: string): number {
    const { true_value, measured, commanded } = this.points.get(point) ?? {}
    const value = true_value ?? measured ?? commanded
    if (typeof value !== 'number') throw new Error(`${point} is not a number`)
    return value
  }

  /** What the network sees of a switch. */
  isOn(point: string): boolean {
    const { measured, commanded } = this.points.get(point) ?? {}
    return (measured ?? commanded) === true
  }

  async stop(): Promise<void> {
    this.#socket.close()
    await this.#bms?.stop()
    await this.#core.stop()
  }

  #take(message: ServerMessage): void {
    if (message.type === 'accepted') this.#answer(message.id)
    if (message.type === 'refused') this.#answer(message.id, message.reason)
    if (message.type !== 'state') return
    this.#state = message
    this.time = message.time
    for (const [id, values] of Object.entries(message.points)) this.points.set(id, values)
    this.activity.push(...message.activity)
    for (const watch of [...this.#watchers]) watch(message)
  }

  #answer(id: number, refused?: string): void {
    this.#answers.get(id)?.(refused)
    this.#answers.delete(id)
  }
}

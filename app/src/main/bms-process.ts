import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { extname, join } from 'node:path'
import { backup, DatabaseSync } from 'node:sqlite'
import type { BmsAddress, BmsDevice, CoreAddress } from '../preload/api'
import type { Protocol } from '../shared/bms-api'
import { type DevicesOnNetwork, type Launch, LocalProgram } from './core-process'

/** Runs `bsim-bms run` in step with a building, at most one at a time. */
export class BmsProcess extends LocalProgram {
  #project = ''
  #time: CoreAddress = { port: 0, key: '' }
  readonly #trusted: string

  /**
   * `trusted` is the file with the certificate of the devices that the app starts itself. Nobody
   * has to say that it is right. The core may make it later.
   */
  constructor(
    program: string,
    failed: ((reason: string) => void) | undefined,
    whenMissing: string | undefined,
    trusted: string,
  ) {
    super(program, failed, whenMissing)
    this.#trusted = trusted
  }

  /**
   * Starts the BMS unless it runs already. `project` is its folder. At `time` it gets the simulated
   * time from the core, and nothing else.
   */
  startWith(project: string, time: CoreAddress): Promise<BmsAddress> {
    this.#project = project
    this.#time = time
    return this.start()
  }

  protected prepare(key: string): Launch {
    return {
      options: [
        'run',
        this.#project,
        '--follow',
        String(this.#time.port),
        '--api',
        '--trust',
        this.#trusted,
      ],
      input: [this.#time.key, key],
    }
  }
}

/** More than the BMS needs to tell the page what it has read, in milliseconds. */
const TIME_TO_TELL = 1000

/** The address list of a device, as far as the app needs it. */
interface AddressList {
  device: string
  protocol: Protocol
  host: string
  port: number
  /** Of a BACnet device. */
  device_number?: number
  /** Of a device behind a Modbus gateway. */
  unit_number?: number | undefined
}

/** Where the BMS keeps what it stores while it runs, in its project folder. */
const DATA = 'data'
const TRENDS = join(DATA, 'trends.sqlite')

/** The settings that a person can change in the BMS. */
const SETTINGS = 'control.json'

/** How the BMS reads the devices, and where it searches for them. */
const PROJECT = 'project.json'

/** More pages than any file has, so that the trends are copied at once and not between two writes. */
const ALL_PAGES = 2 ** 31 - 1

/** An id as in the building file. It becomes the name of a file, so nothing else may be in it. */
const ID = /^[a-z0-9]+(-[a-z0-9]+)*$/

/** Where the other files of a project name the points of its devices. */
const NAMING_POINTS = ['control.json', 'alarms.json', 'trends.json']

/** Where the BMS searches for BACnet devices when its project does not say it. */
const USUAL_ROUTER = '127.0.0.1:47808'

/** The settings in `project.json`, as far as the app needs them. */
interface Settings {
  readonly poll: { readonly interval_s: number; readonly timeout_s: number }
  readonly bacnet?: { readonly router?: string }
}

function readAddressList(text: string): AddressList {
  const list = JSON.parse(text) as Partial<AddressList> | null
  const { device, protocol, host, port, device_number } = list ?? {}
  const isDevice = typeof device === 'string' && ID.test(device)
  const isKnown =
    protocol === 'modbus-tcp' ||
    protocol === 'opc-ua' ||
    (protocol === 'bacnet-ip' && Number.isInteger(device_number))
  if (!isDevice || !isKnown || host !== '127.0.0.1' || !port) {
    throw new Error('This is not the address list of a device in this building.')
  }
  return { device, protocol, host, port }
}

/**
 * The project folder of the BMS. Its address lists have the usual ports. When the devices have other
 * ones in this run, the BMS gets a copy with those. What it stores in the copy goes with the app,
 * unless it is saved.
 */
export class BmsProject {
  readonly #folder: string
  #copy: string | undefined

  constructor(folder: string) {
    this.#folder = folder
  }

  /** The devices that the BMS knows. */
  devices(): BmsDevice[] {
    return this.#lists().map(({ list: { device, protocol } }) => ({ id: device, protocol }))
  }

  /**
   * Adds a device, or replaces its addresses, also with those of another protocol. Everything else in
   * the project goes on with it, because that names a device by its id. `text` is its address list, as
   * the core exports it or the BMS has found it.
   */
  add(text: string): void {
    const { device } = readAddressList(text)
    writeFileSync(this.#fileOf(device), text)
  }

  /** Takes a device out, unless the BMS needs it for something else. */
  remove(device: string): void {
    if (!this.devices().some(({ id }) => id === device)) return
    const user = NAMING_POINTS.find((name) => {
      const file = join(this.#folder, name)
      return existsSync(file) && readFileSync(file, 'utf8').includes(`"${device}/`)
    })
    if (user) throw new Error(`${user} of the BMS project uses a point of ${device}.`)
    rmSync(this.#fileOf(device))
  }

  /** How long the BMS needs at most until it has read the devices once more, in milliseconds. */
  timeToRead(): number {
    const { poll } = this.#settings()
    // It waits for an answer, and once more after it has connected again.
    return (poll.interval_s + 2 * poll.timeout_s) * 1000 + TIME_TO_TELL
  }

  /** The folder to run the BMS in when the devices are where `network` says. */
  async at(network: DevicesOnNetwork): Promise<string> {
    const lists = this.#lists().map(({ file, list }) => {
      const now = network.find({ id: list.device, protocol: list.protocol })
      if (!now) return { file, list, isMoved: false }
      const { host, port, number = list.device_number, unit } = now
      const isMoved =
        host !== list.host ||
        port !== list.port ||
        number !== list.device_number ||
        unit !== list.unit_number
      const moved = {
        ...list,
        host,
        port,
        ...(number !== undefined && { device_number: number }),
        // One that is not behind a gateway any more has none.
        unit_number: unit,
      }
      return { file, list: moved, isMoved }
    })
    const { router } = network
    const settings = this.#settings()
    const place = router && `${router.host}:${String(router.port)}`
    const isElsewhere = place !== undefined && place !== (settings.bacnet?.router ?? USUAL_ROUTER)
    if (!this.#copy && !isElsewhere && !lists.some(({ isMoved }) => isMoved)) return this.#folder

    const copy = (this.#copy ??= await this.#makeCopy())
    const devices = join(copy, 'devices')
    for (const file of readdirSync(devices).filter((it) => extname(it) === '.json')) {
      if (!lists.some((it) => it.file === file)) rmSync(join(devices, file))
    }
    for (const { file, list } of lists) writeFileSync(join(devices, file), JSON.stringify(list))
    // The BMS searches for new devices there.
    const bacnet = place === undefined ? settings.bacnet : { ...settings.bacnet, router: place }
    writeFileSync(join(copy, PROJECT), JSON.stringify({ ...settings, bacnet }))
    return copy
  }

  #settings(): Settings {
    return JSON.parse(readFileSync(join(this.#folder, PROJECT), 'utf8')) as Settings
  }

  /** Whether the user has changed settings in the copy that are not in the folder. */
  hasUnsavedSettings(): boolean {
    // Without this file the BMS only reads, and nothing can be changed.
    if (!this.#copy || !existsSync(join(this.#copy, SETTINGS))) return false
    const own = join(this.#folder, SETTINGS)
    return !existsSync(own) || !readFileSync(join(this.#copy, SETTINGS)).equals(readFileSync(own))
  }

  /** Puts what the BMS has stored in the copy in the folder too. The BMS may be running. */
  async save(settings: boolean): Promise<void> {
    if (!this.#copy) return
    if (settings) this.#saveSettings(this.#folder)
    await copyTrends(this.#copy, this.#folder)
  }

  /** Puts the project, with everything that the BMS has stored, in a new folder. */
  async saveTo(folder: string): Promise<void> {
    copyWithoutData(this.#folder, folder)
    this.#saveSettings(folder)
    await copyTrends(this.#copy ?? this.#folder, folder)
  }

  #saveSettings(folder: string): void {
    if (!this.#copy || !this.hasUnsavedSettings()) return
    cpSync(join(this.#copy, SETTINGS), join(folder, SETTINGS))
  }

  removeCopy(): void {
    if (this.#copy) rmSync(this.#copy, { recursive: true, force: true, maxRetries: 5 })
    this.#copy = undefined
  }

  /** The file of a device that the project has already, or that of a new one. */
  #fileOf(device: string): string {
    const known = ID.test(device) && this.#lists().find(({ list }) => list.device === device)?.file
    if (!known && !ID.test(device)) throw new Error(`"${device}" is not the id of a device.`)
    return join(this.#folder, 'devices', known || `${device}.json`)
  }

  #lists(): { file: string; list: AddressList }[] {
    const folder = join(this.#folder, 'devices')
    const files = readdirSync(folder).filter((file) => extname(file) === '.json')
    return files.map((file) => ({
      file,
      list: JSON.parse(readFileSync(join(folder, file), 'utf8')) as AddressList,
    }))
  }

  async #makeCopy(): Promise<string> {
    const copy = mkdtempSync(join(tmpdir(), 'building-simulator-bms-'))
    copyWithoutData(this.#folder, copy)
    await copyTrends(this.#folder, copy)
    return copy
  }
}

function copyWithoutData(from: string, to: string): void {
  cpSync(from, to, { recursive: true, filter: (path) => path !== join(from, DATA) })
}

/** Copies the trends from one project to another, also while a BMS writes them. */
async function copyTrends(from: string, to: string): Promise<void> {
  if (!existsSync(join(from, TRENDS))) return
  mkdirSync(join(to, DATA), { recursive: true })
  // Git must not see them, as in a folder that the BMS has made.
  writeFileSync(join(to, DATA, '.gitignore'), '*\n')
  const trends = new DatabaseSync(join(from, TRENDS))
  try {
    await backup(trends, join(to, TRENDS), { rate: ALL_PAGES })
  } finally {
    trends.close()
  }
}

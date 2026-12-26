import type { BmsDevice } from '../../preload/api'
import type { ProtocolName } from '../../shared/api'

/** The address list of a device as JSON, as the core exports it or the BMS has found it. */
export interface NewDevice {
  readonly id: string
  readonly protocol: ProtocolName
  readonly addressList: string
}

/**
 * Which devices are in the project of the BMS. Nobody tells a BMS about a new device by itself: as in
 * a real building, a person has to add it. The main process keeps the project.
 */
export interface BmsProject {
  /** The devices, or `null` when the building has no BMS. */
  readonly devices: () => Promise<readonly BmsDevice[] | null>
  /** Adds a device by its address list, as the core exports it. Gives the devices after that. */
  readonly add: (addressList: string) => Promise<readonly BmsDevice[] | null>
  readonly remove: (device: string) => Promise<readonly BmsDevice[] | null>
}

/** The same list for the page. `null` as long as it is not known, and when there is no BMS. */
export class BmsList {
  #devices: readonly BmsDevice[] | null = null
  readonly #project: BmsProject
  readonly #restart: () => Promise<void>

  /** `restart` lets a BMS that runs read its project again. */
  constructor(project: BmsProject, restart: () => Promise<void>) {
    this.#project = project
    this.#restart = restart
  }

  /** Reads which devices the project has. */
  async load(): Promise<void> {
    this.#devices = await this.#project.devices()
  }

  /** The ids of the devices that the BMS looks for. */
  get devices(): readonly string[] {
    return this.#devices?.map(({ id }) => id) ?? []
  }

  /** `undefined` when the building has no BMS that could know it. */
  knows(device: string): boolean | undefined {
    return this.#devices?.some(({ id }) => id === device)
  }

  /** The protocol that the BMS uses for a device. `undefined` when it does not know it. */
  protocolOf(device: string): ProtocolName | undefined {
    return this.#devices?.find(({ id }) => id === device)?.protocol
  }

  /**
   * Adds devices, or lets the BMS use another protocol for those that it has. Gives the ids of those
   * that are now as they were given. For the others, the app has told the user why.
   */
  async add(devices: readonly NewDevice[]): Promise<readonly string[]> {
    const added: string[] = []
    for (const { id, protocol, addressList } of devices) {
      this.#devices = await this.#project.add(addressList)
      if (this.protocolOf(id) === protocol) added.push(id)
    }
    if (added.length > 0) await this.#restart()
    return added
  }

  /** Gives whether the BMS does without the device now. */
  async remove(device: string): Promise<boolean> {
    this.#devices = await this.#project.remove(device)
    if (this.knows(device)) return false
    await this.#restart()
    return true
  }
}

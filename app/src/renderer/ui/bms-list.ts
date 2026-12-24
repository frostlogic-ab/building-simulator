/**
 * Which devices are in the project of the BMS. Nobody tells a BMS about a new device by itself: as in
 * a real building, a person has to add it. The main process keeps the project.
 */
export interface BmsProject {
  /** The ids of the devices, or `null` when the building has no BMS. */
  readonly devices: () => Promise<readonly string[] | null>
  /** Adds a device by its address list, as the core exports it. Gives the devices after that. */
  readonly add: (addressList: string) => Promise<readonly string[] | null>
  readonly remove: (device: string) => Promise<readonly string[] | null>
}

/** The same list for the page. `null` as long as it is not known, and when there is no BMS. */
export class BmsList {
  #devices: readonly string[] | null = null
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
    return this.#devices ?? []
  }

  /** `undefined` when the building has no BMS that could know it. */
  knows(device: string): boolean | undefined {
    return this.#devices?.includes(device)
  }

  /** Gives whether the BMS has the device now. When it has not, the app has told the user why. */
  async add(device: string, addressList: string): Promise<boolean> {
    this.#devices = await this.#project.add(addressList)
    if (!this.knows(device)) return false
    await this.#restart()
    return true
  }

  /** Gives whether the BMS does without the device now. */
  async remove(device: string): Promise<boolean> {
    this.#devices = await this.#project.remove(device)
    if (this.knows(device)) return false
    await this.#restart()
    return true
  }
}

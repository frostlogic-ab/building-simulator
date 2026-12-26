import type { Protocol } from '../shared/bms-api'

/** Where the page reaches the core: a WebSocket on 127.0.0.1. */
export interface CoreAddress {
  readonly port: number
  /** The core lets in only those who know it. It is made anew for each start. */
  readonly key: string
}

/** A device in the project of the BMS, and the protocol that the BMS uses for it. */
export interface BmsDevice {
  readonly id: string
  readonly protocol: Protocol
}

/** Where the page reaches the BMS, in the same way. Its key is another one. */
export type BmsAddress = CoreAddress

/** A video that is being written to where the user has chosen. The page does not learn where that is. */
export interface VideoFile {
  readonly name: string
  /** Puts bytes at this place in the video. It fails with a reason for the user. */
  readonly write: (bytes: Uint8Array, position: number) => Promise<void>
  /**
   * The video is whole. Only then is there a file with its name. Gives the name, which is another one
   * when the file that had it before cannot be replaced.
   */
  readonly finish: () => Promise<string>
  /** Leaves nothing of the video. */
  readonly discard: () => Promise<void>
}

/**
 * What the page can reach outside its sandbox, as `window.buildingSimulator`, together with the
 * `BuildingsApi`.
 */
export interface BuildingSimulatorApi {
  /** The operating system, for example `win32` or `darwin`. */
  readonly platform: string
  /** Whether the 3D view must use WebGL 2 even where WebGPU works. Tests ask for it. */
  readonly forceWebGL: boolean
  /**
   * Whether the frames of a video are only drafts, which are drawn small and fast. Tests ask for it
   * on a computer without a graphics card, where each frame in Film quality takes many seconds.
   */
  readonly draftVideos: boolean
  /**
   * Starts the core unless it runs already. Gives `null` when it could not start. The app has then
   * told the user why.
   */
  readonly startCore: () => Promise<CoreAddress | null>
  /** Ends the core if it still runs, and starts a new one. The building begins from its start. */
  readonly restartCore: () => Promise<CoreAddress | null>
  /**
   * Starts the BMS for the building that was started last, unless it runs already. Gives `null` when
   * it could not start, as `startCore` does, and `'absent'` when the building has no BMS. It ends
   * with the building.
   */
  readonly startBms: () => Promise<BmsAddress | 'absent' | null>
  /** Ends the BMS. The building goes on without it. */
  readonly stopBms: () => Promise<void>
  /** The devices in the project of the BMS, or `null` when the building has no BMS. */
  readonly bmsDevices: () => Promise<readonly BmsDevice[] | null>
  /**
   * Adds a device to the project of the BMS, which reads it at its next start. One that is there
   * already gets the new addresses, also over another protocol. `addressList` is what the core
   * exports for the device as JSON, or what the BMS has found. Gives the devices after that. When
   * the device is not among them as it was given, the app has told the user why.
   */
  readonly addToBms: (addressList: string) => Promise<readonly BmsDevice[] | null>
  /** Takes a device out of the project of the BMS, in the same way. */
  readonly removeFromBms: (device: string) => Promise<readonly BmsDevice[] | null>
  /**
   * Calls `listener` when the app has ended the BMS and it is to start again, because the building
   * is saved in another folder.
   */
  readonly onBmsMoved: (listener: () => void) => void
  /**
   * The examples of equipment with a program that come with the app: the text of the `equipment.json`
   * of each, by the id of the type.
   */
  readonly examples: () => Promise<Readonly<Record<string, string>>>
  /**
   * Copies the example with this id to the user's own equipment, where the core finds it. When it
   * gives `false`, the app has told the user why.
   */
  readonly copyExample: (id: string) => Promise<boolean>
  /**
   * Lets the program of a piece of equipment start, and remembers that. Call it only when the user
   * has said so. `fingerprint` tells which program they were shown.
   */
  readonly allowProgram: (equipment: string, fingerprint: string) => void
  /**
   * Asks the user where to save a video, and begins to write it. `null` when they do not want to. There
   * is one at a time. Until it is finished or discarded, the page goes on at full speed behind other
   * windows, and the computer does not go to sleep.
   */
  readonly createVideo: (suggestedName: string) => Promise<VideoFile | null>
}

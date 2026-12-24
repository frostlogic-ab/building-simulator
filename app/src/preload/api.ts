/** Where the page reaches the core: a WebSocket on 127.0.0.1. */
export interface CoreAddress {
  readonly port: number
  /** The core lets in only those who know it. It is made anew for each start. */
  readonly key: string
}

/** What the page can reach outside its sandbox, as `window.buildingSimulator`. */
export interface BuildingSimulatorApi {
  /** The operating system, for example `win32` or `darwin`. */
  readonly platform: string
  /** Whether the 3D view must use WebGL 2 even where WebGPU works. Tests ask for it. */
  readonly forceWebGL: boolean
  /**
   * Starts the core unless it runs already. Gives `null` when it could not start. The app has then
   * told the user why.
   */
  readonly startCore: () => Promise<CoreAddress | null>
  /** Ends the core if it still runs, and starts a new one. The building begins from its start. */
  readonly restartCore: () => Promise<CoreAddress | null>
  /**
   * Lets the program of a piece of equipment start, and remembers that. Call it only when the user
   * has said so. `fingerprint` tells which program they were shown.
   */
  readonly allowProgram: (equipment: string, fingerprint: string) => void
}

/** What the page can reach outside its sandbox, as `window.buildingSimulator`. */
export interface BuildingSimulatorApi {
  /** The operating system, for example `win32` or `darwin`. */
  readonly platform: string
}

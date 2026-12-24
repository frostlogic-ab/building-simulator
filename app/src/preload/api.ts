/** What the page can reach outside its sandbox, as `window.buildingSimulator`. */
export interface BuildingSimulatorApi {
  /** The operating system, for example `win32` or `darwin`. */
  readonly platform: string
  /** Whether the 3D view must use WebGL 2 even where WebGPU works. Tests ask for it. */
  readonly forceWebGL: boolean
}

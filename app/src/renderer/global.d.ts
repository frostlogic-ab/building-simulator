import type { BuildingSimulatorApi } from '../preload/api'

declare global {
  interface Window {
    readonly buildingSimulator: BuildingSimulatorApi
  }
}

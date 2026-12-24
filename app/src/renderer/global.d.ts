import type { BuildingSimulatorApi } from '../preload/api'
import type { BuildingsApi } from '../shared/start-api'

declare global {
  interface Window {
    readonly buildingSimulator: BuildingSimulatorApi & BuildingsApi
  }
}

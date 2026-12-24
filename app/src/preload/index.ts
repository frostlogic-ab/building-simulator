import { contextBridge, ipcRenderer } from 'electron'
import type { BuildingSimulatorApi, CoreAddress } from './api'

const api: BuildingSimulatorApi = {
  platform: process.platform,
  startCore: () => ipcRenderer.invoke('core:start') as Promise<CoreAddress | null>,
  restartCore: () => ipcRenderer.invoke('core:restart') as Promise<CoreAddress | null>,
}

contextBridge.exposeInMainWorld('buildingSimulator', api)

import { contextBridge, ipcRenderer } from 'electron'
import type { BmsAddress, BuildingSimulatorApi, CoreAddress } from './api'

const api: BuildingSimulatorApi = {
  platform: process.platform,
  forceWebGL: process.env['BSIM_FORCE_WEBGL'] === '1',
  startCore: () => ipcRenderer.invoke('core:start') as Promise<CoreAddress | null>,
  restartCore: () => ipcRenderer.invoke('core:restart') as Promise<CoreAddress | null>,
  startBms: () => ipcRenderer.invoke('bms:start') as Promise<BmsAddress | null>,
  stopBms: () => ipcRenderer.invoke('bms:stop') as Promise<void>,
}

contextBridge.exposeInMainWorld('buildingSimulator', api)

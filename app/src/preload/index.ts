import { contextBridge, ipcRenderer } from 'electron'
import type { BuildingSimulatorApi, CoreAddress } from './api'

const api: BuildingSimulatorApi = {
  platform: process.platform,
  forceWebGL: process.env['BSIM_FORCE_WEBGL'] === '1',
  startCore: () => ipcRenderer.invoke('core:start') as Promise<CoreAddress | null>,
  restartCore: () => ipcRenderer.invoke('core:restart') as Promise<CoreAddress | null>,
  allowProgram: (equipment, fingerprint) => {
    ipcRenderer.send('core:allow-program', equipment, fingerprint)
  },
}

contextBridge.exposeInMainWorld('buildingSimulator', api)

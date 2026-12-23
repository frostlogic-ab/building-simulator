import { contextBridge, ipcRenderer } from 'electron'
import type { TrialApi } from './api'

const api: TrialApi = {
  computer: () => ipcRenderer.invoke('trial:computer') as ReturnType<TrialApi['computer']>,
  saveBenchmark: (result) => ipcRenderer.invoke('trial:save-benchmark', result) as Promise<string>,
  saveVideo: (video) => ipcRenderer.invoke('trial:save-video', video) as Promise<string>,
}

contextBridge.exposeInMainWorld('trial', api)

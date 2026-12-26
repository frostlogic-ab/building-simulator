import { contextBridge, ipcRenderer } from 'electron'
import type { BuildingsApi, BuildingSummary, Change, Choice } from '../shared/start-api'
import type { BmsAddress, BmsDevice, BuildingSimulatorApi, CoreAddress, VideoFile } from './api'

/** As `ipcRenderer.invoke`, but it fails with only what the main process has said. */
async function ask(channel: string, ...values: unknown[]): Promise<unknown> {
  try {
    return (await ipcRenderer.invoke(channel, ...values)) as unknown
  } catch (error) {
    const said = error instanceof Error ? error.message : String(error)
    throw new Error(said.replace(/^Error invoking remote method '[^']*': (\w*Error: )?/, ''), {
      cause: error,
    })
  }
}

async function createVideo(suggestedName: string): Promise<VideoFile | null> {
  const name = (await ask('video:create', suggestedName)) as string | null
  if (name === null) return null
  return {
    name,
    write: (bytes, position) => ask('video:write', bytes, position) as Promise<void>,
    finish: () => ask('video:finish') as Promise<string>,
    discard: () => ask('video:discard') as Promise<void>,
  }
}

const api: BuildingSimulatorApi & BuildingsApi = {
  platform: process.platform,
  forceWebGL: process.env['BSIM_FORCE_WEBGL'] === '1',
  draftVideos: process.env['BSIM_DRAFT_VIDEOS'] === '1',
  startCore: () => ipcRenderer.invoke('core:start') as Promise<CoreAddress | null>,
  restartCore: () => ipcRenderer.invoke('core:restart') as Promise<CoreAddress | null>,
  startBms: () => ipcRenderer.invoke('bms:start') as Promise<BmsAddress | 'absent' | null>,
  stopBms: () => ipcRenderer.invoke('bms:stop') as Promise<void>,
  onBmsMoved: (listener) => {
    ipcRenderer.on('bms:moved', () => {
      listener()
    })
  },
  bmsDevices: () => ipcRenderer.invoke('bms:devices') as Promise<readonly BmsDevice[] | null>,
  addToBms: (addressList) =>
    ipcRenderer.invoke('bms:add-device', addressList) as Promise<readonly BmsDevice[] | null>,
  removeFromBms: (device) =>
    ipcRenderer.invoke('bms:remove-device', device) as Promise<readonly BmsDevice[] | null>,
  examples: () => ipcRenderer.invoke('examples:all') as Promise<Readonly<Record<string, string>>>,
  copyExample: (id) => ipcRenderer.invoke('examples:copy', id) as Promise<boolean>,
  allowProgram: (equipment, fingerprint) => {
    ipcRenderer.send('core:allow-program', equipment, fingerprint)
  },
  createVideo,
  openBuilding: () => ipcRenderer.invoke('buildings:open') as Promise<BuildingSummary | null>,
  choice: () => ipcRenderer.invoke('buildings:choice') as Promise<Choice>,
  startFromTemplate: (template, options) =>
    ipcRenderer.invoke('buildings:from-template', template, options) as Promise<void>,
  openRecent: (folder) => ipcRenderer.invoke('buildings:recent', folder) as Promise<void>,
  browse: () => ipcRenderer.invoke('buildings:browse') as Promise<void>,
  saveAsTemplate: (name) =>
    ipcRenderer.invoke('buildings:save-as-template', name) as Promise<string | null>,
  onChange: (listener) => {
    ipcRenderer.on('buildings:change', (_, change: Change) => {
      listener(change)
    })
  },
  onSaveAsTemplate: (listener) => {
    ipcRenderer.on('buildings:name-template', () => {
      listener()
    })
  },
}

contextBridge.exposeInMainWorld('buildingSimulator', api)

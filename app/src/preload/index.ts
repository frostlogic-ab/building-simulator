import { contextBridge } from 'electron'
import type { BuildingSimulatorApi } from './api'

const api: BuildingSimulatorApi = {
  platform: process.platform,
  forceWebGL: process.env['BSIM_FORCE_WEBGL'] === '1',
}

contextBridge.exposeInMainWorld('buildingSimulator', api)

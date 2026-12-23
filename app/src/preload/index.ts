import { contextBridge } from 'electron'
import type { BuildingSimulatorApi } from './api'

const api: BuildingSimulatorApi = { platform: process.platform }

contextBridge.exposeInMainWorld('buildingSimulator', api)

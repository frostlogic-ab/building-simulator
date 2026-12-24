import { existsSync } from 'node:fs'
import { delimiter, join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { pathToFileURL } from 'node:url'
import { app, BrowserWindow, dialog, ipcMain, Menu, session } from 'electron'
import type { BmsAddress, CoreAddress } from '../preload/api'
import { BmsProcess, BmsProject } from './bms-process'
import { builtProgram, CoreProcess, packedProgram } from './core-process'
import { copyExample, examplesIn } from './examples'
import { appMenu } from './menu'
import { keepOnAppPage } from './navigation'
import { keepOwnCopy } from './user-building'
import { connectWithoutOrigin } from './without-origin'

/** The folder of the repository. The packaged app does not have it. */
const root = join(import.meta.dirname, '../../..')
const userFolder = app.getPath('userData')

/** Where the app finds what is not in its own code. */
const files = app.isPackaged
  ? {
      core: packedProgram(process.resourcesPath, 'bsim-core'),
      bms: packedProgram(process.resourcesPath, 'bsim-bms'),
      // The user's own, because the packed one is never changed.
      building: join(userFolder, 'buildings/one-room'),
      examples: join(process.resourcesPath, 'examples'),
      licences: join(process.resourcesPath, 'licences'),
    }
  : {
      core: builtProgram(root, 'bsim-core'),
      bms: builtProgram(root, 'bsim-bms'),
      building: join(root, 'buildings/one-room'),
      examples: join(root, 'examples'),
      licences: join(root, 'app/out/licences'),
    }

/** The Vite dev server under `npm run dev`, otherwise the built page. */
function appPageUrl(): string {
  const devServer = process.env['ELECTRON_RENDERER_URL']
  if (!app.isPackaged && devServer) return new URL(devServer).href
  return pathToFileURL(join(import.meta.dirname, '../renderer/index.html')).href
}

/** Until the app can open buildings. */
const buildingFolder = process.env['BSIM_BUILDING'] ?? files.building
const whenMissing = app.isPackaged ? 'Install the app again.' : undefined

function createCore(): CoreProcess {
  // Two apps cannot give their devices the same ports. The tests therefore ask for free ones.
  const modbusPort = process.env['BSIM_MODBUS_PORT']
  const bacnetPort = process.env['BSIM_BACNET_PORT']
  // The folders are separated as in `PATH`.
  const equipment = (process.env['BSIM_EQUIPMENT'] ?? '').split(delimiter).filter(Boolean)
  return new CoreProcess(
    files.core,
    [
      buildingFolder,
      ...equipment.flatMap((folder) => ['--equipment', folder]),
      ...(modbusPort ? ['--modbus-port', modbusPort] : []),
      ...(bacnetPort ? ['--bacnet-port', bacnetPort] : []),
    ],
    whenMissing,
  )
}

async function startCore(): Promise<CoreAddress> {
  if (app.isPackaged) {
    const packed = join(process.resourcesPath, 'buildings/one-room')
    keepOwnCopy(packed, files.building, join(userFolder, 'packed-buildings/one-room'))
  }
  return core.start()
}

/** Starts the BMS with the building that runs now. */
async function runBms(): Promise<BmsAddress> {
  const { time, devices } = await core.forBms(bmsProject.devices())
  const address = await bms.startWith(bmsProject.at(devices), time)
  void stopAfterReading(core.ended, bms.ended, bmsProject)
  return address
}

/**
 * When the building is gone, the BMS may ask the devices once more, so that it can tell that none
 * answers. After that it would only go on with the clock of the computer. `bmsEnded` is of the BMS
 * that ran with that building, because another one may run by then.
 */
async function stopAfterReading(
  coreEnded: Promise<void>,
  bmsEnded: Promise<void>,
  bmsProject: BmsProject,
): Promise<void> {
  await coreEnded
  await Promise.race([bmsEnded, sleep(bmsProject.timeToRead())])
  if (bms.ended === bmsEnded) await bms.stop()
}

/**
 * Tells the user why a program did not start. `message` says which one. The page only learns that it
 * did not.
 */
async function addressOrNull(
  address: Promise<CoreAddress>,
  message: string,
): Promise<CoreAddress | null> {
  try {
    return await address
  } catch (error) {
    showProblem(message, error instanceof Error ? error.message : String(error))
    return null
  }
}

/** Gives the devices of the BMS after `change`. When that failed, the user hears why. */
function changeBmsProject(
  change: (bmsProject: BmsProject) => void,
  message: string,
): string[] | null {
  // Not every building has a BMS.
  if (!existsSync(bmsFolder)) return null
  try {
    change(bmsProject)
  } catch (error) {
    showProblem(message, error instanceof Error ? error.message : String(error))
  }
  return bmsProject.devices()
}

function showProblem(message: string, detail: string): void {
  console.error(`${message}:`, detail)
  const [window] = BrowserWindow.getAllWindows()
  // Without a window the app is about to close.
  if (window) void dialog.showMessageBox(window, { type: 'error', message, detail })
}

async function createWindow(appPage: string): Promise<void> {
  const window = new BrowserWindow({
    width: 1280,
    height: 800,
    // The frame of the page fits in this, and not in less.
    minWidth: 860,
    minHeight: 480,
    webPreferences: {
      preload: join(import.meta.dirname, '../preload/index.cjs'),
      contextIsolation: true,
      sandbox: true,
      nodeIntegration: false,
    },
  })
  await window.loadURL(appPage)
}

const appPage = appPageUrl()
const core = createCore()
// It has a port before it has read all of its files, so it can still find a problem in them then.
const bms = new BmsProcess(
  files.bms,
  (reason) => {
    // The page says so when the building is gone.
    if (core.isRunning) showProblem('The BMS has stopped unexpectedly', reason)
  },
  whenMissing,
)
const bmsFolder = join(buildingFolder, 'bms')
const bmsProject = new BmsProject(bmsFolder)
/** The building that the page has asked for last. The BMS waits for it. */
let building: Promise<CoreAddress | null> = Promise.resolve(null)

keepOnAppPage(app, appPage)

ipcMain.handle('core:start', () => {
  building = addressOrNull(startCore(), 'The building could not start')
  return building
})
ipcMain.handle('core:restart', () => {
  const restarted = bms.stop().then(() => core.restart())
  building = addressOrNull(restarted, 'The building could not start')
  return building
})
ipcMain.handle('bms:start', async () => {
  // The first start of the packaged app also makes the folder of the building.
  const isRunning = (await building) !== null
  // Not every building has a BMS.
  if (!existsSync(bmsFolder)) return 'absent'
  return isRunning ? addressOrNull(runBms(), 'The BMS could not start') : null
})
ipcMain.handle('bms:stop', () => bms.stop())
ipcMain.handle('bms:devices', () => (existsSync(bmsFolder) ? bmsProject.devices() : null))
ipcMain.handle('bms:add-device', (_, addressList: unknown) =>
  changeBmsProject((it) => {
    it.add(String(addressList))
  }, 'The device could not be added to the BMS'),
)
ipcMain.handle('bms:remove-device', (_, device: unknown) =>
  changeBmsProject((it) => {
    it.remove(String(device))
  }, 'The device could not be taken out of the BMS'),
)
ipcMain.handle('examples:all', () => examplesIn(files.examples))
ipcMain.handle('examples:copy', async (_, id: unknown) => {
  try {
    await copyExample(files.core, files.examples, String(id))
    return true
  } catch (error) {
    showProblem(
      'The example could not be copied',
      error instanceof Error ? error.message : String(error),
    )
    return false
  }
})
ipcMain.on('core:allow-program', (_, equipment: unknown, fingerprint: unknown) => {
  if (typeof equipment !== 'string' || typeof fingerprint !== 'string') return
  core.allowProgram(equipment, fingerprint)
})

Menu.setApplicationMenu(Menu.buildFromTemplate(appMenu(files.licences)))

app.on('window-all-closed', () => {
  app.quit()
})

app.on('will-quit', (event) => {
  if (!core.isRunning && !bms.isRunning) return
  event.preventDefault()
  void Promise.all([bms.stop(), core.stop()]).then(() => {
    app.quit()
  })
})

app.on('quit', () => {
  bmsProject.removeCopy()
})

app
  .whenReady()
  .then(() => {
    connectWithoutOrigin(session.defaultSession, (port) => port === core.port || port === bms.port)
    return createWindow(appPage)
  })
  .catch((error: unknown) => {
    console.error('Could not open the window:', error)
    app.exit(1)
  })

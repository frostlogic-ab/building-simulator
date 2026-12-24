import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { app, BrowserWindow, dialog, ipcMain, session } from 'electron'
import type { BmsAddress, CoreAddress } from '../preload/api'
import { BmsProcess, BmsProject } from './bms-process'
import { builtProgram, CoreProcess } from './core-process'
import { keepOnAppPage } from './navigation'
import { connectWithoutOrigin } from './without-origin'

/** The Vite dev server under `npm run dev`, otherwise the built page. */
function appPageUrl(): string {
  const devServer = process.env['ELECTRON_RENDERER_URL']
  if (!app.isPackaged && devServer) return new URL(devServer).href
  return pathToFileURL(join(import.meta.dirname, '../renderer/index.html')).href
}

const root = join(import.meta.dirname, '../../..')

function createCore(): CoreProcess {
  // Two apps cannot give their devices the same ports. The tests therefore ask for free ones.
  const modbusPort = process.env['BSIM_MODBUS_PORT']
  return new CoreProcess(builtProgram(root, 'bsim-core'), [
    join(root, 'buildings/one-room'),
    ...(modbusPort ? ['--modbus-port', modbusPort] : []),
  ])
}

/** Starts the BMS with the building that runs now. */
async function runBms(): Promise<BmsAddress> {
  const { time, devices } = await core.forBms(bmsProject.devices())
  const address = await bms.startWith(bmsProject.at(devices), time)
  // Without the building it would go on with the clock of the computer, and find every device silent.
  void core.ended.then(() => bms.stop())
  return address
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
const bms = new BmsProcess(builtProgram(root, 'bsim-bms'), (reason) => {
  // The page says so when the building is gone.
  if (core.isRunning) showProblem('The BMS has stopped unexpectedly', reason)
})
const bmsProject = new BmsProject(join(root, 'buildings/one-room/bms'))
/** The building that the page has asked for last. The BMS waits for it. */
let building: Promise<CoreAddress | null> = Promise.resolve(null)

keepOnAppPage(app, appPage)

ipcMain.handle('core:start', () => {
  building = addressOrNull(core.start(), 'The building could not start')
  return building
})
ipcMain.handle('core:restart', () => {
  const restarted = bms.stop().then(() => core.restart())
  building = addressOrNull(restarted, 'The building could not start')
  return building
})
ipcMain.handle('bms:start', async () =>
  (await building) ? addressOrNull(runBms(), 'The BMS could not start') : null,
)
ipcMain.handle('bms:stop', () => bms.stop())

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

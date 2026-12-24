import { delimiter, join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { app, BrowserWindow, dialog, ipcMain, Menu, session } from 'electron'
import type { CoreAddress } from '../preload/api'
import { builtProgram, CoreProcess, packedProgram } from './core-process'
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
      // The user's own, because the packed one is never changed.
      building: join(userFolder, 'buildings/one-room'),
      licences: join(process.resourcesPath, 'licences'),
    }
  : {
      core: builtProgram(root, 'bsim-core'),
      building: join(root, 'buildings/one-room'),
      licences: join(root, 'app/out/licences'),
    }

/** The Vite dev server under `npm run dev`, otherwise the built page. */
function appPageUrl(): string {
  const devServer = process.env['ELECTRON_RENDERER_URL']
  if (!app.isPackaged && devServer) return new URL(devServer).href
  return pathToFileURL(join(import.meta.dirname, '../renderer/index.html')).href
}

function createCore(): CoreProcess {
  // Two apps cannot give their devices the same ports. The tests therefore ask for free ones.
  const modbusPort = process.env['BSIM_MODBUS_PORT']
  // Until the app can open buildings. The equipment folders are separated as in `PATH`.
  const building = process.env['BSIM_BUILDING'] ?? files.building
  const equipment = (process.env['BSIM_EQUIPMENT'] ?? '').split(delimiter).filter(Boolean)
  return new CoreProcess(
    files.core,
    [
      building,
      ...equipment.flatMap((folder) => ['--equipment', folder]),
      ...(modbusPort ? ['--modbus-port', modbusPort] : []),
    ],
    app.isPackaged ? 'Install the app again.' : undefined,
  )
}

async function startCore(): Promise<CoreAddress> {
  if (app.isPackaged) {
    const packed = join(process.resourcesPath, 'buildings/one-room')
    keepOwnCopy(packed, files.building, join(userFolder, 'packed-buildings/one-room'))
  }
  return core.start()
}

/** Tells the user why the core did not start. The page only learns that it did not. */
async function addressOrNull(address: Promise<CoreAddress>): Promise<CoreAddress | null> {
  try {
    return await address
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error)
    console.error('The core did not start:', detail)
    const [window] = BrowserWindow.getAllWindows()
    // Without a window the app is about to close.
    if (window) {
      const message = 'The building could not start'
      void dialog.showMessageBox(window, { type: 'error', message, detail })
    }
    return null
  }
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

keepOnAppPage(app, appPage)

ipcMain.handle('core:start', () => addressOrNull(startCore()))
ipcMain.handle('core:restart', () => addressOrNull(core.restart()))
ipcMain.on('core:allow-program', (_, equipment: unknown, fingerprint: unknown) => {
  if (typeof equipment !== 'string' || typeof fingerprint !== 'string') return
  core.allowProgram(equipment, fingerprint)
})

Menu.setApplicationMenu(Menu.buildFromTemplate(appMenu(files.licences)))

app.on('window-all-closed', () => {
  app.quit()
})

app.on('will-quit', (event) => {
  if (!core.isRunning) return
  event.preventDefault()
  void core.stop().then(() => {
    app.quit()
  })
})

app
  .whenReady()
  .then(() => {
    connectWithoutOrigin(session.defaultSession, (port) => port === core.port)
    return createWindow(appPage)
  })
  .catch((error: unknown) => {
    console.error('Could not open the window:', error)
    app.exit(1)
  })

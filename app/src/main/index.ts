import { cpSync, existsSync } from 'node:fs'
import { delimiter, join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { pathToFileURL } from 'node:url'
import { app, BrowserWindow, dialog, ipcMain, Menu, session, shell } from 'electron'
import type { BmsAddress, BmsDevice, CoreAddress } from '../preload/api'
import type { Change, Choice, ChosenOptions } from '../shared/start-api'
import { BmsProcess, BmsProject } from './bms-process'
import { checkBuilding, withCore } from './core-link'
import { builtProgram, CoreProcess, packedProgram } from './core-process'
import { copyExample, examplesIn } from './examples'
import { fileMenu, followBuilding } from './file-menu'
import { fileName, Files } from './files'
import { appMenu } from './menu'
import { keepOnAppPage } from './navigation'
import { Recent, summaryOf } from './recent'
import { copyTemplate, freeFolder, nameOfCopy, templatesIn } from './templates'
import { Videos } from './videos'
import { connectWithoutOrigin } from './without-origin'

/** The folder of the repository. The packaged app does not have it. */
const root = join(import.meta.dirname, '../../..')

/** Where the app finds what is not in its own code. */
const files = app.isPackaged
  ? {
      core: packedProgram(process.resourcesPath, 'bsim-core'),
      bms: packedProgram(process.resourcesPath, 'bsim-bms'),
      templates: join(process.resourcesPath, 'templates'),
      examples: join(process.resourcesPath, 'examples'),
      changes: join(process.resourcesPath, 'changes.html'),
      limits: join(process.resourcesPath, 'limits.html'),
      licences: join(process.resourcesPath, 'licences'),
    }
  : {
      core: builtProgram(root, 'bsim-core'),
      bms: builtProgram(root, 'bsim-bms'),
      templates: join(root, 'templates'),
      examples: join(root, 'examples'),
      changes: join(root, 'app/out/changes.html'),
      limits: join(root, 'app/out/limits.html'),
      licences: join(root, 'app/out/licences'),
    }

/** The Vite dev server under `npm run dev`, otherwise the built page. */
function appPageUrl(): string {
  const devServer = process.env['ELECTRON_RENDERER_URL']
  if (!app.isPackaged && devServer) return new URL(devServer).href
  return pathToFileURL(join(import.meta.dirname, '../renderer/index.html')).href
}

/** Where the user finds their buildings, unless they choose another place. */
const ownFolder =
  process.env['BSIM_BUILDINGS_FOLDER'] ?? join(app.getPath('documents'), 'Building Simulator')
/** Where the core keeps what belongs to the user and to no building. It finds the folder in the same way. */
const userFolder =
  process.env['BSIM_USER_FOLDER'] || join(app.getPath('appData'), 'Building Simulator')
const recent = new Recent(app.getPath('userData'))

const wantedFirst = process.env['BSIM_BUILDING']
/** The folder of the building that is open. Without one, the page shows the start page. */
let buildingFolder = wantedFirst ? resolve(wantedFirst) : undefined
const whenMissing = app.isPackaged ? 'Install the app again.' : undefined

/** What the core is started with, to run the building in `folder`, from `moment` if there is one. */
function coreOptions(folder: string, moment?: string): string[] {
  // The folders are separated as in `PATH`.
  const equipment = (process.env['BSIM_EQUIPMENT'] ?? '').split(delimiter).filter(Boolean)
  return [
    folder,
    ...equipment.flatMap((it) => ['--equipment', it]),
    ...(moment ? ['--moment', moment] : []),
  ]
}

function createCore(): CoreProcess {
  const options = buildingFolder === undefined ? [] : serveOptions(buildingFolder)
  return new CoreProcess(files.core, options, whenMissing)
}

function serveOptions(folder: string, moment?: string): string[] {
  // Two apps cannot give their devices the same ports. The tests therefore ask for free ones.
  const modbusPort = process.env['BSIM_MODBUS_PORT']
  const bacnetPort = process.env['BSIM_BACNET_PORT']
  const opcuaPort = process.env['BSIM_OPCUA_PORT']
  return [
    ...coreOptions(folder, moment),
    '--templates',
    files.templates,
    ...(modbusPort ? ['--modbus-port', modbusPort] : []),
    ...(bacnetPort ? ['--bacnet-port', bacnetPort] : []),
    ...(opcuaPort ? ['--opcua-port', opcuaPort] : []),
  ]
}

/** Not every building has a BMS. */
function bmsProjectIn(folder: string | undefined): BmsProject | undefined {
  if (folder === undefined) return undefined
  const bmsFolder = join(folder, 'bms')
  return existsSync(bmsFolder) ? new BmsProject(bmsFolder) : undefined
}

/** Starts the core, after a change of the building if there is one. */
async function startCore(): Promise<CoreAddress> {
  await changed
  const folder = buildingFolder
  if (folder === undefined) throw new Error('No building is open.')
  const address = await core.start()
  recent.opened(folder)
  return address
}

/** Starts the BMS with the building that runs now. */
async function runBms(bmsProject: BmsProject): Promise<BmsAddress> {
  const { time, network } = await core.forBms(bmsProject.devices())
  const address = await bms.startWith(await bmsProject.at(network), time)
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
): BmsDevice[] | null {
  // Not every building has a BMS.
  if (!bmsProject) return null
  try {
    change(bmsProject)
  } catch (error) {
    showProblem(message, error instanceof Error ? error.message : String(error))
  }
  return bmsProject.devices()
}

function showProblem(message: string, detail: string): void {
  console.error(`${message}:`, detail)
  const window = appWindow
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
  appWindow = window
  window.on('closed', () => {
    appWindow = undefined
  })
  let mayClose = false
  let isAsking = false
  window.on('close', (event) => {
    if (mayClose) return
    event.preventDefault()
    if (isAsking) return
    isAsking = true
    void fileCommands.mayClose(window).then(async (answer) => {
      if (answer) await keepState()
      isAsking = false
      mayClose = answer
      if (answer) window.close()
    })
  })
  await window.loadURL(appPage)
}

/**
 * Keeps how the building is now, so that it can go on from there when it is opened again. The trends
 * of the BMS up to now belong to that.
 */
async function keepState(): Promise<void> {
  const folder = buildingFolder
  const address = core.isRunning ? await building : null
  if (folder === undefined || !address) return
  try {
    await withCore(address, async ({ send, time }) => {
      await send({ type: 'set-mode', mode: { type: 'paused' } })
      await send({ type: 'save-moment', file: recent.newState(folder) })
      recent.left(folder, time)
    })
    await bmsProject?.save(false)
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error)
    showProblem('The building begins from its start when you open it again', reason)
  }
}

/**
 * Runs another building, or another moment. The page then starts anew, and asks for the core.
 * Without a folder, no building runs after that.
 */
async function changeBuilding(folder?: string, moment?: string): Promise<void> {
  const next = folder ?? buildingFolder
  const change: Change = {
    kind: folder === undefined ? 'closing' : 'opening',
    name: (next === undefined ? undefined : summaryOf(next)?.name) ?? 'the building',
  }
  appWindow?.webContents.send('buildings:change', change)
  await keepState()
  const stopped = Promise.all([bms.stop(), core.stop()])
  buildingFolder = folder
  building = Promise.resolve(null)
  changed = stopped.then(() => {
    bmsProject?.removeCopy()
    core.options = folder === undefined ? [] : serveOptions(folder, moment)
    bmsProject = bmsProjectIn(folder)
    followBuilding(folder !== undefined)
  })
  // Before the core is gone, so that the page does not say that the building has stopped.
  appWindow?.webContents.reload()
  await changed
}

/** Goes on in `folder`, where the core has saved the building. The rest of its files follow here. */
async function moveBuilding(folder: string): Promise<void> {
  const before = buildingFolder
  if (before === undefined) return
  const hadBms = bms.isRunning
  await bms.stop()
  try {
    const moments = join(before, 'moments')
    if (existsSync(moments)) cpSync(moments, join(folder, 'moments'), { recursive: true })
    await bmsProject?.saveTo(join(folder, 'bms'))
    bmsProject?.removeCopy()
  } finally {
    buildingFolder = folder
    core.options = serveOptions(folder)
    bmsProject = bmsProjectIn(folder)
    recent.opened(folder)
    if (hadBms) appWindow?.webContents.send('bms:moved')
  }
}

const appPage = appPageUrl()
let appWindow: BrowserWindow | undefined
const videos = new Videos(() => appWindow)
const core = createCore()
// It has a port before it has read all of its files, so it can still find a problem in them then.
const bms = new BmsProcess(
  files.bms,
  (reason) => {
    // The page says so when the building is gone.
    if (core.isRunning) showProblem('The BMS has stopped unexpectedly', reason)
  },
  whenMissing,
  join(userFolder, 'opcua/server/certificate.der'),
)
let bmsProject = bmsProjectIn(buildingFolder)
/** Settles when the building that the user has opened can start. */
let changed: Promise<void> = Promise.resolve()
/** The building that the page has asked for last. The BMS waits for it. */
let building: Promise<CoreAddress | null> = Promise.resolve(null)

const fileCommands = new Files(
  {
    get folder() {
      return buildingFolder
    },
    core: async () => (core.isRunning ? building : null),
    hasUnsavedSettings: () => bmsProject?.hasUnsavedSettings() ?? false,
    saveBms: async (settings) => bmsProject?.save(settings),
    check: (folder, moment) => checkBuilding(files.core, coreOptions(folder, moment)),
    change: changeBuilding,
    moveTo: moveBuilding,
    isKnown: (folder) => recent.has(folder),
    stateOf: (folder) => recent.stateOf(folder),
    copyTemplate: async (id, options) => {
      const { templates } = await templatesIn(files.core, files.templates)
      const template = templates.find((it) => it.id === id)
      if (!template) throw new Error(`There is no template ${id}.`)
      const folder = freeFolder(ownFolder, fileName(nameOfCopy(template, options)))
      return copyTemplate(files.core, files.templates, id, options, folder)
    },
  },
  () => appWindow,
  ownFolder,
  showProblem,
)

/** Everything that the start page shows. */
async function choice(): Promise<Choice> {
  const found = await templatesIn(files.core, files.templates).catch((error: unknown) => ({
    templates: [],
    problems: [error instanceof Error ? error.message : String(error)],
  }))
  const folder = buildingFolder
  const open =
    folder === undefined ? null : { folder, template: summaryOf(folder)?.template ?? null }
  return { ...found, recent: recent.all(), open, copiesIn: ownFolder }
}

keepOnAppPage(app, appPage, (page) => void shell.openExternal(page))

ipcMain.handle('core:start', () => {
  building = addressOrNull(startCore(), 'The building could not start')
  return building
})
ipcMain.handle('core:restart', () => {
  // It begins from its start, also when a moment was opened.
  if (buildingFolder !== undefined) core.options = serveOptions(buildingFolder)
  const restarted = bms.stop().then(() => core.restart())
  building = addressOrNull(restarted, 'The building could not start')
  return building
})
ipcMain.handle('bms:start', async () => {
  const isRunning = (await building) !== null
  if (!bmsProject) return 'absent'
  return isRunning ? addressOrNull(runBms(bmsProject), 'The BMS could not start') : null
})
ipcMain.handle('bms:stop', () => bms.stop())
ipcMain.handle('bms:devices', () => bmsProject?.devices() ?? null)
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

ipcMain.handle('buildings:open', async () => {
  // Another one can only be opened when the last one has stopped.
  if (buildingFolder === undefined) await changed
  if (buildingFolder === undefined) return null
  const unknown = { name: 'Building', place: null, template: null }
  return summaryOf(buildingFolder) ?? unknown
})
ipcMain.handle('buildings:choice', choice)
ipcMain.handle('buildings:from-template', (_, template: unknown, options: unknown) =>
  fileCommands.startFromTemplate(String(template), options as ChosenOptions),
)
ipcMain.handle('buildings:recent', (_, folder: unknown) => fileCommands.openRecent(String(folder)))
ipcMain.handle('buildings:browse', () => fileCommands.open())
ipcMain.handle('buildings:save-as-template', (_, name: unknown) =>
  fileCommands.saveAsTemplate(String(name)),
)

const menu = fileMenu(fileCommands, () => {
  appWindow?.webContents.send('buildings:name-template')
})
// Help > About, or the menu of the app on macOS.
app.setAboutPanelOptions({
  applicationName: 'Building Simulator',
  applicationVersion: app.getVersion(),
  copyright: 'Copyright © 2026 Georges Chitiga',
})
Menu.setApplicationMenu(Menu.buildFromTemplate(appMenu(menu, files)))
followBuilding(buildingFolder !== undefined)

app.on('window-all-closed', () => {
  app.quit()
})

app.on('will-quit', (event) => {
  if (!core.isRunning && !bms.isRunning && !videos.isWriting) return
  event.preventDefault()
  void Promise.all([bms.stop(), core.stop(), videos.discard()]).then(() => {
    app.quit()
  })
})

app.on('quit', () => {
  bmsProject?.removeCopy()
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

import { mkdir, writeFile } from 'node:fs/promises'
import { cpus, totalmem, version } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { app, BrowserWindow, ipcMain } from 'electron'
import { keepOnAppPage } from '../src/main/navigation'
import type { BenchmarkResult } from './api'

const page = pathToFileURL(join(import.meta.dirname, '../renderer/index.html')).href
const resultsFolder = join(import.meta.dirname, '../../../trial/results')

// Without these the frame rate stops at what the screen can show, and the benchmark could not
// tell a computer that just reaches 60 from one that has room to spare.
app.commandLine.appendSwitch('disable-frame-rate-limit')
app.commandLine.appendSwitch('disable-gpu-vsync')

// Lets the page read the name of the graphics card that WebGPU draws with.
app.commandLine.appendSwitch('enable-webgpu-developer-features')

/** What the computer is, for the results. Holds nothing that names the person using it. */
const describeComputer = () => ({
  processor: cpus()[0]?.model.trim() ?? 'unknown',
  memoryGB: Math.round(totalmem() / 2 ** 30),
  system: `${version()} (${process.platform} ${process.arch})`,
})

async function save(name: string, extension: string, content: string | Uint8Array) {
  const moment = new Date().toISOString().slice(0, 19).replaceAll(':', '-')
  const file = join(resultsFolder, `${name}-${moment}.${extension}`)
  await mkdir(resultsFolder, { recursive: true })
  await writeFile(file, content)
  return file
}

ipcMain.handle('trial:save-benchmark', (_event, result: BenchmarkResult) => {
  const report = {
    ...result,
    date: new Date().toISOString(),
    computer: describeComputer(),
    electron: process.versions.electron,
  }
  return save('benchmark', 'json', `${JSON.stringify(report, null, 2)}\n`)
})
ipcMain.handle('trial:save-video', (_event, video: ArrayBuffer) =>
  save('film', 'mp4', new Uint8Array(video)),
)

keepOnAppPage(app, page)

app.on('window-all-closed', () => {
  app.quit()
})

app
  .whenReady()
  .then(async () => {
    const window = new BrowserWindow({
      width: 1600,
      height: 940,
      backgroundColor: '#0c1420',
      webPreferences: {
        preload: join(import.meta.dirname, '../preload/preload.cjs'),
        contextIsolation: true,
        sandbox: true,
        nodeIntegration: false,
        // The benchmark and the export go on when another window covers this one.
        backgroundThrottling: false,
      },
    })
    const address = new URL(page)
    // Computers without a graphics card, such as those that run the tests, cannot use WebGPU.
    if (process.env['BSIM_FORCE_WEBGL'] === '1') address.searchParams.set('renderer', 'webgl')
    // The end-to-end test runs a short benchmark and a short film, in small pictures.
    if (process.env['BSIM_TRIAL_SHORT'] === '1') address.searchParams.set('short', '')
    await window.loadURL(address.href)
  })
  .catch((error: unknown) => {
    console.error('Could not open the 3D trial:', error)
    app.exit(1)
  })

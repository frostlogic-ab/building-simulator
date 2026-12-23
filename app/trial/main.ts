import { mkdir, writeFile } from 'node:fs/promises'
import { cpus, totalmem, version } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { app, BrowserWindow, ipcMain } from 'electron'
import { keepOnAppPage } from '../src/main/navigation'
import type { BenchmarkResult, Computer } from './api'
import { graphicsCardName } from './graphics-card'

const page = pathToFileURL(join(import.meta.dirname, '../renderer/index.html')).href
const resultsFolder = join(import.meta.dirname, '../../../trial/results')

// Without these the frame rate stops at what the screen can show, and the benchmark could not
// tell a computer that just reaches 60 from one that has room to spare.
app.commandLine.appendSwitch('disable-frame-rate-limit')
app.commandLine.appendSwitch('disable-gpu-vsync')

async function describeComputer(): Promise<Computer> {
  const gpu = (await app.getGPUInfo('complete')) as { auxAttributes?: { glRenderer?: string } }
  return {
    processor: cpus()[0]?.model.trim() ?? 'unknown',
    memoryGB: Math.round(totalmem() / 2 ** 30),
    system: `${version()} (${process.platform} ${process.arch})`,
    graphicsCard: graphicsCardName(gpu.auxAttributes?.glRenderer ?? 'unknown'),
  }
}

async function save(name: string, extension: string, content: string | Uint8Array) {
  const moment = new Date().toISOString().slice(0, 19).replaceAll(':', '-')
  const file = join(resultsFolder, `${name}-${moment}.${extension}`)
  await mkdir(resultsFolder, { recursive: true })
  await writeFile(file, content)
  return file
}

ipcMain.handle('trial:computer', describeComputer)
ipcMain.handle('trial:save-benchmark', async (_event, result: BenchmarkResult) => {
  const { processor, memoryGB, system } = await describeComputer()
  const report = {
    ...result,
    date: new Date().toISOString(),
    computer: { processor, memoryGB, system },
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
    await window.loadURL(page)
  })
  .catch((error: unknown) => {
    console.error('Could not open the 3D trial:', error)
    app.exit(1)
  })

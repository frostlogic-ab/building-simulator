import { execFileSync } from 'node:child_process'
import { readFileSync, rmSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { _electron, expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { ALL_FORMATS, EncodedPacketSink, FilePathSource, Input } from 'mediabunny'
import type { BenchmarkResult } from '../trial/api'

const appFolder = join(import.meta.dirname, '..')

// Drawing the room takes a while on a computer without a graphics card.
test.describe.configure({ timeout: 120_000 })

let app: ElectronApplication
let page: Page

test.beforeAll(async () => {
  // The time limit above is for the tests only. Building on a slow computer needs its own.
  test.setTimeout(120_000)
  // The trial is built apart from the app, so `npm run build` leaves it out.
  const electronVite = join(appFolder, 'node_modules/electron-vite/bin/electron-vite.js')
  execFileSync(
    process.execPath,
    [electronVite, 'build', '--config', 'trial/electron.vite.config.ts'],
    { cwd: appFolder },
  )
  // A short benchmark and a short film, in small pictures.
  const env = { ...process.env, BSIM_TRIAL_SHORT: '1' } as Record<string, string>
  delete env['ELECTRON_RENDERER_URL']
  delete env['ELECTRON_RUN_AS_NODE']
  app = await _electron.launch({ args: [join(appFolder, 'out/trial/main/main.js')], env })
  page = await app.firstWindow()
})

test.afterAll(async () => {
  await app.close()
})

test('draws 50 pipes and names the renderer and the graphics card', async () => {
  const renderer =
    process.env['BSIM_FORCE_WEBGL'] === '1'
      ? /^Drawing with WebGL 2$/
      : /^Drawing with (WebGPU|WebGL 2)$/
  await expect(page.locator('#renderer')).toHaveText(renderer, { timeout: 110_000 })
  await expect(page.locator('#pipes')).toHaveText('50')
  await expect(page.locator('#graphics-card')).not.toHaveText(/^(Unknown)?$/)
  await expect(page.getByRole('button', { name: 'Run benchmark' })).toBeEnabled()
})

/** Presses the button, waits until the job is done and gives back the file it saved. */
async function savedFile(name: string): Promise<string> {
  const button = page.getByRole('button', { name })
  await button.click()
  // The buttons are off for as long as the job runs.
  await expect(button).toBeEnabled({ timeout: 110_000 })
  const status = page.getByRole('status')
  await expect(status).toHaveText(/Saved as /)
  const file = (await status.innerText()).split('Saved as ')[1] ?? ''
  expect(dirname(file)).toBe(join(appFolder, 'trial/results'))
  return file
}

test('the benchmark writes what it measured as a JSON file', async () => {
  const file = await savedFile('Run benchmark')
  try {
    const report = JSON.parse(readFileSync(file, 'utf8')) as BenchmarkResult
    expect(report).toEqual({
      averageFps: expect.any(Number),
      slowest1PercentFps: expect.any(Number),
      resolution: '320 x 180',
      graphicsCard: await page.locator('#graphics-card').innerText(),
      renderer: (await page.locator('#renderer').innerText()).replace('Drawing with ', ''),
      quality: 'live',
      frames: expect.any(Number),
      seconds: expect.any(Number),
      date: expect.stringMatching(/^\d{4}-\d\d-\d\dT/),
      computer: {
        processor: expect.any(String),
        memoryGB: expect.any(Number),
        system: expect.stringContaining(process.platform),
      },
      electron: expect.stringMatching(/^\d+\./),
    })
    expect(report.seconds).toBeGreaterThanOrEqual(1)
    // The time in the file is rounded to a tenth of a second.
    const average = report.frames / report.seconds
    expect(Math.abs(report.averageFps - average)).toBeLessThan(average * 0.1)
    expect(report.slowest1PercentFps).toBeGreaterThan(0)
    expect(report.slowest1PercentFps).toBeLessThanOrEqual(report.averageFps)
  } finally {
    rmSync(file, { force: true })
  }
})

test('the export writes a video with every frame', async () => {
  const file = await savedFile('Export 4K video')
  const input = new Input({ formats: ALL_FORMATS, source: new FilePathSource(file) })
  try {
    const track = await input.getPrimaryVideoTrack()
    if (!track) throw new Error('The file has no video')
    expect([await track.getDisplayWidth(), await track.getDisplayHeight()]).toEqual([640, 360])
    const times: number[] = []
    for await (const packet of new EncodedPacketSink(track).packets()) {
      times.push(Math.round(packet.timestamp * 60))
    }
    expect(times.toSorted((a, b) => a - b)).toEqual([...Array(12).keys()])
  } finally {
    input.dispose()
    rmSync(file, { force: true })
  }
})

import { execFileSync } from 'node:child_process'
import { readFileSync, rmSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { _electron, expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { BenchmarkResult, TrialApi } from '../trial/api'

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
  const env = { ...process.env } as Record<string, string>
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

test('writes the benchmark as a JSON file in trial/results', async () => {
  const result: BenchmarkResult = {
    averageFps: 61.5,
    slowest1PercentFps: 48.2,
    resolution: '1920 x 1080',
    graphicsCard: 'Test card',
    renderer: 'WebGPU',
    quality: 'live',
    frames: 3690,
    seconds: 60,
  }
  const file = await page.evaluate(
    (saved) => (globalThis as unknown as { trial: TrialApi }).trial.saveBenchmark(saved),
    result,
  )
  try {
    expect(dirname(file)).toBe(join(appFolder, 'trial/results'))
    expect(JSON.parse(readFileSync(file, 'utf8'))).toEqual({
      ...result,
      date: expect.stringMatching(/^\d{4}-\d\d-\d\dT/),
      computer: {
        processor: expect.any(String),
        memoryGB: expect.any(Number),
        system: expect.stringContaining(process.platform),
      },
      electron: expect.stringMatching(/^\d+\./),
    })
  } finally {
    rmSync(file, { force: true })
  }
})

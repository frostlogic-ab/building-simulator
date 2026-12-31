import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { goToTime } from '../core-clock'
import { launchApp } from '../launch'
import { pixelsAcross, untilSharp } from '../resolution'

// `scripts/speed-in-app.mjs` starts this, with these in the environment.

/** For how many minutes the office must hold 60x. */
const MINUTES = Number(process.env['BSIM_SPEED_MINUTES'] ?? '10')
/** Which graphics chip draws, on a computer with two: `low-power` or `high-performance`. */
const CHIP = process.env['BSIM_SPEED_CHIP']

const OFFICE = join(import.meta.dirname, '../../../templates/office')
/** The office fills up in the morning, and is full of people and air for the rest of the ten hours. */
const MORNING = '2026-01-12T07:00'
const SPEED = 60
/** The picture that is measured, in CSS pixels. */
const WINDOW = { width: 1920, height: 1080 }

/** What is looked at when the screen is no limit. */
const VIEWS = [
  { name: 'the whole building', system: 'Everything' },
  { name: 'open office 2', system: 'Everything', room: 'Open office 2' },
  { name: 'the ventilation', system: 'Ventilation' },
  { name: 'the heating', system: 'Heating' },
  { name: 'the cooling', system: 'Cooling' },
  { name: 'the electricity', system: 'Electricity' },
] as const

test.describe.configure({ retries: 0, timeout: (MINUTES + 8) * 60_000 })

/** Opens the office in the morning with its BMS, and lets it run at 60x. */
async function open(...switches: string[]): Promise<{ app: ElectronApplication; page: Page }> {
  const chip = CHIP ? [`--force_${CHIP.replace('-', '_')}_gpu`] : []
  const app = await launchApp({ BSIM_BUILDING: OFFICE }, [...chip, ...switches])
  const page = await app.firstWindow()
  await app.evaluate(({ BrowserWindow }, { width, height }) => {
    BrowserWindow.getAllWindows()[0]?.setContentSize(width, height)
  }, WINDOW)
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  await goToTime(page, MORNING)
  const speed = page.getByRole('button', { name: `${String(SPEED)}×`, exact: true })
  await speed.click()
  await expect(speed).toHaveAttribute('aria-pressed', 'true')
  await untilSharp(page)
  return { app, page }
}

interface Watched {
  /** Mean, in frames per second. */
  rate: number
  /** The rate in the slowest hundredth of the frames. */
  slowest: number
  /** How fast the simulated time went, over all of it and in the slowest ten seconds. */
  speed: number
  slowestSpeed: number
}

/** Counts frames and looks at the simulated clock for so many seconds. */
function watch(page: Page, seconds: number): Promise<Watched> {
  return page.evaluate<Watched>(`new Promise((resolve) => {
    const simulated = () => Date.parse(document.querySelector('time').dateTime + 'Z') / 1000
    const look = () => ({ real: performance.now() / 1000, simulated: simulated() })
    const speedOf = (from, to) => (to.simulated - from.simulated) / (to.real - from.real)
    const looks = [look()]
    const frames = []
    let last = performance.now()
    const next = () => {
      const now = performance.now()
      frames.push(now - last)
      last = now
      const begun = now / 1000 - looks[0].real
      if (begun >= Math.min(looks.length * 10, ${String(seconds)})) looks.push(look())
      if (begun < ${String(seconds)}) return requestAnimationFrame(next)
      const mean = (some) => some.reduce((sum, it) => sum + it, 0) / some.length
      const slowest = frames.toSorted((a, b) => b - a).slice(0, Math.ceil(frames.length / 100))
      const speeds = looks.slice(1).map((it, index) => speedOf(looks[index], it))
      resolve({
        rate: 1000 / mean(frames),
        slowest: 1000 / mean(slowest),
        speed: speedOf(looks[0], looks.at(-1)),
        slowestSpeed: Math.min(...speeds),
      })
    }
    requestAnimationFrame(next)
  })`)
}

/** What draws, for example `WebGPU on ANGLE (Apple, ...)`. */
async function rendererOf(page: Page): Promise<string> {
  const chip = await page.evaluate<string>(`(async () => {
    const adapter = await navigator.gpu?.requestAdapter({ powerPreference: 'high-performance' })
    const { description, vendor, architecture } = adapter?.info ?? {}
    return description || [vendor, architecture].filter(Boolean).join(' ') || 'no WebGPU'
  })()`)
  return `${(await page.locator('#stage').getAttribute('data-renderer')) ?? ''} on ${chip}`
}

/** `speed-in-app.mjs` looks for these lines. */
const tell = (text: string) => {
  console.log(`measured: ${text}`)
}

const number = (it: number) => it.toFixed(it < 100 ? 1 : 0)

test(`the office holds ${String(SPEED)}x with the app open and its BMS running`, async () => {
  const { app, page } = await open()
  try {
    const { rate, slowest, speed, slowestSpeed } = await watch(page, MINUTES * 60)
    const { text } = await pixelsAcross(page)
    tell(`renderer | ${await rendererOf(page)}`)
    tell(`speed for ${String(MINUTES)} minutes | ${number(speed)}x`)
    tell(`speed in the slowest ten seconds | ${number(slowestSpeed)}x`)
    tell(`frames per second | ${number(rate)}, and ${number(slowest)} in the slowest 1%`)
    tell(`picture | ${text}`)
    await page.getByRole('button', { name: 'BMS' }).click()
    await expect(page.getByRole('switch', { name: 'BMS running' })).toBeChecked()
    expect(speed).toBeGreaterThan(SPEED * 0.99)
  } finally {
    await app.close()
  }
})

test('how many frames per second the office can have when the screen is no limit', async () => {
  const { app, page } = await open('--disable-frame-rate-limit', '--disable-gpu-vsync')
  try {
    for (const { name, system, ...view } of VIEWS) {
      await page.keyboard.press('Escape')
      await page.locator('.systems').getByRole('button', { name: system }).click()
      if ('room' in view) {
        const panel = page.locator('#stage-panel')
        await panel.getByRole('button', { name: view.room, exact: true }).click()
      }
      // The camera flies there, and what is left out fades.
      await page.waitForTimeout(3000)
      const { rate, slowest } = await watch(page, 8)
      const { text } = await pixelsAcross(page)
      tell(`frames per second with ${name} | ${number(rate)}, and ${number(slowest)} (${text})`)
    }
  } finally {
    await app.close()
  }
})

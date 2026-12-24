import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { launchApp } from './launch'

// Each test starts an app of its own, so they can run at the same time.
test.describe.configure({ mode: 'parallel', timeout: 60_000 })

let app: ElectronApplication
let page: Page

test.beforeAll(async () => {
  app = await launchApp()
  page = await app.firstWindow()
  await expect(speed('1×')).toHaveAttribute('aria-pressed', 'true')
})

test.afterAll(async () => {
  await app.close()
})

const speed = (name: string) => page.getByRole('button', { name, exact: true })

/** The simulated time and the time of this computer at one moment, both in seconds. */
function now(): Promise<{ simulated: number; real: number }> {
  return page.evaluate(`({
    simulated: Date.parse(document.querySelector('time').dateTime + 'Z') / 1000,
    real: performance.now() / 1000,
  })`)
}

/** How fast the simulated clock really goes, over `seconds` of real time. */
async function measureSpeed(seconds: number): Promise<number> {
  const from = await now()
  await page.waitForTimeout(seconds * 1000)
  const to = await now()
  return (to.simulated - from.simulated) / (to.real - from.real)
}

async function shownSpeed(): Promise<number> {
  return Number.parseFloat(await page.locator('.true-speed b').innerText())
}

/** Waits for the core to have measured this speed for its whole window of two seconds. */
async function choose(name: string): Promise<void> {
  await speed(name).click()
  await expect(speed(name)).toHaveAttribute('aria-pressed', 'true')
  await page.waitForTimeout(2500)
}

const note = () => page.getByText('Outside software is not waited for')

test('1× follows real time', async () => {
  await choose('1×')
  // A step is half a second, so a short measurement would be too coarse.
  const measured = await measureSpeed(6)
  expect(measured).toBeGreaterThan(0.85)
  expect(measured).toBeLessThan(1.15)
  await expect(note()).toBeHidden()
})

for (const chosen of [60, 600]) {
  test(`${String(chosen)}× goes that fast, or says how fast it really goes`, async () => {
    await choose(`${String(chosen)}×`)
    const measured = await measureSpeed(4)
    const shown = await shownSpeed()
    // The computer may be too slow for the chosen speed, but never faster than it.
    expect(measured).toBeLessThan(chosen * 1.05)
    expect(measured).toBeGreaterThan(chosen / 4)
    expect(shown / measured).toBeGreaterThan(0.8)
    expect(shown / measured).toBeLessThan(1.25)
    await expect(note()).toBeVisible()
  })
}

test('the space bar pauses, and goes on at the same speed', async () => {
  await choose('60×')
  await page.keyboard.press('Space')
  await expect(speed('Pause')).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByText('Paused')).toBeVisible()
  expect(await measureSpeed(1.5)).toBe(0)
  await expect(note()).toBeHidden()

  await page.keyboard.press('Space')
  await expect(speed('60×')).toHaveAttribute('aria-pressed', 'true')
  expect(await measureSpeed(2)).toBeGreaterThan(10)
})

test('the pause button pauses, and a speed goes on', async () => {
  await choose('Pause')
  expect(await measureSpeed(1.5)).toBe(0)
  await choose('1×')
  expect(await measureSpeed(3)).toBeGreaterThan(0.5)
})

import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { sendToCore } from './core-commands'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  app = await launchApp()
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  // The BMS would stop the unit for the night. Without it, only the tests decide.
  await page.evaluate(`(async () => {
    await window.buildingSimulator.startBms()
    await window.buildingSimulator.stopBms()
  })()`)
  await sendToCore(page, { type: 'write', point: 'ahu-1/auto', value: true })
})

test.afterAll(async () => {
  await app.close()
})

/** What the 3D view says about what can be seen in it. It comes from the shapes on the stage. */
const seen = () => page.locator('#equipment-in-3d')

type Lamp = 'green' | 'yellow'

/** How many pixels of the 3D view, between the bars and panels, have the colour of the lamp. */
async function pixelsOf(lamp: Lamp): Promise<number> {
  const clip = await page.evaluate<{
    x: number
    y: number
    width: number
    height: number
  }>(`(() => {
    const box = (selector) => document.querySelector(selector).getBoundingClientRect()
    const [x, y] = [box('nav').right, box('header').bottom]
    return { x, y, width: box('#stage-panel').left - x, height: box('footer').top - y }
  })()`)
  const image = (await page.screenshot({ clip })).toString('base64')
  return app.evaluate(
    ({ nativeImage }, [data, colour]) => {
      const pixels = nativeImage.createFromBuffer(Buffer.from(data, 'base64')).toBitmap()
      let count = 0
      for (let i = 0; i < pixels.length; i += 4) {
        const [b, g, r] = [pixels[i] ?? 0, pixels[i + 1] ?? 0, pixels[i + 2] ?? 0]
        const isGreen = g > 110 && g > r * 1.25 && g > b * 1.15
        const isYellow = r > 130 && g > 90 && r > b * 1.7 && g > b * 1.3 && r < g * 1.7
        if (colour === 'green' ? isGreen : isYellow) count++
      }
      return count
    },
    [image, lamp] as const,
  )
}

test('shows the unit, which stands still until it starts', async () => {
  await sendToCore(page, { type: 'set-mode', mode: { type: 'paused' } })
  await page.getByRole('button', { name: 'Air handling unit' }).click()
  await expect(seen()).toContainText('Air handling unit: ')
  await expect(seen()).toContainText('supply fan standing still')
  await expect(page.locator('#stage')).toHaveAccessibleDescription(/Air handling unit: /)
})

test('turns the fans and opens the dampers when the unit starts', async () => {
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  for (const part of ['supply fan turning', 'extract fan turning', 'outdoor damper open']) {
    await expect(seen()).toContainText(part, { timeout: 30_000 })
  }
  await expect(seen()).toContainText('lamp green: running')
  // The camera has arrived, and the lamp is in the picture.
  await expect.poll(() => pixelsOf('green'), { timeout: 30_000 }).toBeGreaterThan(20)
})

test('stops the fans and closes the dampers when the core stops the unit', async () => {
  const green = await pixelsOf('green')
  await sendToCore(page, { type: 'write', point: 'ahu-1/auto', value: false })
  for (const part of [
    'supply fan standing still',
    'extract fan standing still',
    'outdoor damper closed',
    'exhaust damper closed',
    'lamp yellow: stopped',
  ]) {
    await expect(seen()).toContainText(part, { timeout: 30_000 })
  }
  await expect.poll(() => pixelsOf('green'), { timeout: 30_000 }).toBeLessThan(green / 4)
  expect(await pixelsOf('yellow')).toBeGreaterThan(20)
})

test('has no errors', () => {
  expect(problems).toEqual([])
})

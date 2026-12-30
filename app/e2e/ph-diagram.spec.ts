import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Locator, type Page } from '@playwright/test'
import { DEVIATIONS } from '../src/shared/links'
import { sendToCore } from './core-commands'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 240_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')

let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  app = await launchApp({ BSIM_BUILDING: OFFICE })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  await app.close()
})

const panel = () => page.locator('#right')
const diagram = () => panel().locator('.ph-diagram')
const sides = () => diagram().locator('.cycle [data-part]')
const side = (part: string) => diagram().locator(`.cycle [data-part="${part}"]`)
const corner = (id: string) => diagram().locator(`[data-corner="${id}"] td`)
const label = (name: string) =>
  page
    .locator('#sensor-labels li')
    .filter({ has: page.getByText(name, { exact: true }) })
    .locator('b')
const picture = (name: string) => page.screenshot({ path: test.info().outputPath(`${name}.png`) })
const run = (speed: number) => sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed } })
const pause = () => sendToCore(page, { type: 'set-mode', mode: { type: 'paused' } })

async function choose(name: string) {
  await page.locator('.look-at').getByRole('button', { name, exact: true }).dispatchEvent('click')
  await expect(panel().getByRole('heading', { name, exact: true })).toBeVisible()
}

/** The clock stands still. Both then get to the same value, each in its own time. */
async function expectSame(value: Locator, name: string) {
  await expect(label(name)).toHaveText(/\d/)
  await expect(async () => {
    expect(await value.textContent()).toBe(await label(name).textContent())
  }).toPass({ timeout: 10_000 })
}

/** How far the corner behind the compressor is above the one before it, in pixels. */
async function height(): Promise<number> {
  const corners = diagram().locator('.corners circle')
  const [cold, hot] = [await corners.nth(0).boundingBox(), await corners.nth(1).boundingBox()]
  return (cold?.y ?? NaN) - (hot?.y ?? NaN)
}

/** Lets the chiller run for some simulated minutes without a stop, and stops the clock there. */
async function settle() {
  await run(60)
  let since: number | undefined
  await expect
    .poll(
      async () => {
        since = (await sides().count()) === 4 ? (since ?? Date.now()) : undefined
        return since !== undefined && Date.now() - since > 5000
      },
      { timeout: 90_000, intervals: [250] },
    )
    .toBe(true)
  await pause()
  await expect(sides()).toHaveCount(4)
}

/** The colder water it is asked for keeps the compressor running for a while. */
const change = (outdoor: number, coldWater: number) =>
  sendToCore(
    page,
    { type: 'change-physically', point: 'outdoor/temperature', value: outdoor },
    { type: 'write', point: 'chiller-1/cold-water-setpoint', value: coldWater },
  )

test('sees the cycle of the chiller grow taller when it gets warm outdoors', async () => {
  await choose('Chiller')
  await expect(diagram().getByRole('heading', { name: 'Propane in the circuit' })).toBeVisible()
  await change(5, 10)
  await settle()
  const before = await height()
  expect(before).toBeGreaterThan(10)
  await picture('mild')

  // The brine takes some minutes to get warm.
  await change(33, 6)
  await run(60)
  const isTaller = async () => (await sides().count()) === 4 && (await height()) > before * 1.2
  await expect.poll(isTaller, { timeout: 90_000 }).toBe(true)
  await settle()
  await picture('hot')
  expect(await height()).toBeGreaterThan(before * 1.2)
})

test('has the values of the labels on the 3D model at its corners', async () => {
  const pairs = [
    [corner('chiller-1/suction-gas').nth(0), 'Evaporating pressure'],
    [corner('chiller-1/suction-gas').nth(1), 'Suction gas'],
    [corner('chiller-1/hot-gas').nth(0), 'Condensing pressure'],
    [corner('chiller-1/hot-gas').nth(1), 'Hot gas'],
    [corner('chiller-1/liquid').nth(1), 'Liquid'],
    [corner('chiller-1/after-expansion-valve').nth(1), 'Evaporating'],
  ] as const
  for (const [value, name] of pairs) {
    await expectSame(value, name)
  }
})

test('lights up in 3D the part that is pointed at in the diagram', async () => {
  const inPicture = page.locator('#brackets .part')
  await expect(inPicture).toHaveAttribute('d', '')
  await side('chiller-1/compressor').dispatchEvent('pointerenter')
  await expect(inPicture).toHaveAttribute('d', /^M/)
  await expect(side('chiller-1/compressor')).toHaveClass('lit')
  await expect(diagram().locator('.caption')).toContainText('Squeezes the cold gas together.')
  await picture('compressor')
  const compressor = await inPicture.boundingBox()

  await side('chiller-1/compressor').dispatchEvent('pointerleave')
  await expect(inPicture).toHaveAttribute('d', '')
  await expect(diagram().locator('.lit')).toHaveCount(0)

  // And the other way round
  if (!compressor) throw new Error('The compressor is not in the picture')
  await page.mouse.move(compressor.x + compressor.width / 2, compressor.y + compressor.height / 2, {
    steps: 4,
  })
  await expect(side('chiller-1/compressor')).toHaveClass('lit')
  await picture('pointed-in-3d')
})

test('rests when the chiller has stopped', async () => {
  await sendToCore(page, { type: 'write', point: 'chiller-1/auto', value: false })
  await run(60)
  await expect(sides()).toHaveCount(0, { timeout: 60_000 })
  await expect(diagram().locator('.cycle-states')).toContainText('Resting.')
  await expect(diagram().locator('.corners .resting')).toHaveCount(4)
  await pause()
  await picture('resting')
})

test('shows a cycle for each temperature of the refrigeration plant', async () => {
  await choose('Refrigeration plant')
  await expect(diagram().locator('.cycle-states li')).toHaveText([/^Chilled: /, /^Frozen: /])
  await run(60)
  await expect.poll(async () => (await sides().count()) >= 4, { timeout: 100_000 }).toBe(true)
  await pause()
  await expectSame(corner('refrigeration-plant-1/hot-gas').nth(0), 'High pressure')
  await picture('plant')
})

test('says how far to trust it, and opens the deviations in the browser', async () => {
  await app.evaluate(({ shell }) => {
    const opened: string[] = []
    ;(globalThis as { opened?: string[] }).opened = opened
    shell.openExternal = (url) => {
      opened.push(url)
      return Promise.resolve()
    }
  })
  await expect(diagram()).toContainText(
    'Refrigeration is the least accurate part of the simulation',
  )
  await diagram().getByRole('link', { name: 'See the published deviations' }).click()
  await expect
    .poll(() => app.evaluate(() => (globalThis as { opened?: string[] }).opened))
    .toEqual([DEVIATIONS])
  expect(app.windows()).toHaveLength(1)
})

test('has no errors on the page', () => {
  expect(problems).toEqual([])
})

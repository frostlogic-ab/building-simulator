import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 180_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')
/** The parts of the chiller that the refrigerant passes, one after the other. */
const CIRCUIT = ['compressor', 'condenser', 'receiver', 'expansion valve', 'evaporator']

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

/** What the 3D view says about its streams and about the equipment. */
const streams = () => page.locator('#flows-in-3d')
const equipment = () => page.locator('#equipment-in-3d')
const system = () => page.locator('.systems').getByRole('button', { name: 'Cooling' })
const panel = () => page.locator('#right')
const running = () => panel().getByRole('switch', { name: 'Unit running' })
const picture = (name: string) => page.screenshot({ path: test.info().outputPath(`${name}.png`) })

const STATE = '(?:hot gas|cold gas|liquid|mixture)'
const refrigerant = (part: string, moves: string) =>
  new RegExp(`chiller 1 ${part}: ${STATE} at \\S+ °C, ${moves}, #[0-9a-f]{6}`)

test('chooses Cooling, and sees the refrigerant go round', async () => {
  await system().click()
  await expect(system()).toHaveAttribute('aria-pressed', 'true')
  await expect(system()).toContainText(/\d+\.\d kW/)
  const legend = page.locator('.legend')
  for (const name of ['Hot gas', 'Liquid', 'Mixture', 'Cold gas', '22 °C']) {
    await expect(legend).toContainText(name)
  }
  // The compressor starts some minutes after the building does.
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  for (const part of CIRCUIT) {
    await expect(streams()).toHaveText(refrigerant(part, 'moving'), { timeout: 60_000 })
  }
  await expect(streams()).toHaveText(/chiller 1 compressor: hot gas at \S+ °C, moving, #ff5136/, {
    timeout: 60_000,
  })
  // The pipes to the cold rooms are there too, and no water of the heating.
  await expect(streams()).toHaveText(/evaporator 1 liquid pipe: /)
  await expect(streams()).not.toContainText('radiator')
  await sendToCore(page, { type: 'set-mode', mode: { type: 'live' } })
  await picture('cooling')
})

test('opens the chiller', async () => {
  await page
    .locator('.look-at')
    .getByRole('button', { name: 'Chiller', exact: true })
    .dispatchEvent('click')
  await expect(panel().getByRole('heading', { name: 'Chiller' })).toBeVisible()
  await expect(running()).toBeChecked()
  await expect(page.locator('#sensor-labels')).toContainText('Condensing pressure')
  await expect(streams()).toHaveText(refrigerant('compressor', 'moving'))
  await expect(panel()).toContainText(/Cooling\s*\d+(\.\d+)? k?W/)

  await panel().getByRole('tab', { name: 'How it works' }).click()
  await expect(panel()).toContainText('Squeezes the cold gas together.')
  await expect(panel()).toContainText('the least accurate part of the simulation')
  await panel().getByRole('tab', { name: 'Live' }).click()
  await picture('chiller')
})

test('stops it, and sees the flow stop', async () => {
  await running().click()
  await expect(running()).not.toBeChecked()
  expect((await readFromCore(page, 'chiller-1/auto'))?.commanded).toBe(false)
  // What is left of the pressure evens out within some minutes.
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  await expect(equipment()).toHaveText(/Chiller: [^.]*compressor standing still/, {
    timeout: 60_000,
  })
  await expect(streams()).toHaveText(refrigerant('compressor', 'standing still'), {
    timeout: 60_000,
  })
  await expect(streams()).not.toHaveText(refrigerant('compressor', 'moving'))
  await sendToCore(page, { type: 'set-mode', mode: { type: 'live' } })
  await picture('stopped')
})

test('has no errors on the page', () => {
  expect(problems).toEqual([])
})

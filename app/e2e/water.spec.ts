import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 180_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')
const SUPPLY = 'hot-water-station-1/supply-valve'
/** Every tap in one place, and one in another. */
const TAPS = ['taps-1/kitchen', 'taps-1/basin', 'taps-1/toilet', 'taps-2/toilet'] as const
/** From the street, through the meter, to each of those taps. */
const RUNS = [
  'water main 1 main',
  'water main pipe',
  'hot water station 1 supply valve',
  'hot water station 1 water meter',
  'cold water riser',
  'taps 1 cold water pipe',
  'taps 1 kitchen cold',
  'taps 1 kitchen hot',
  'taps 1 basin cold',
  'taps 1 basin hot',
  'taps 1 toilet cold',
  'taps 2 cold water pipe',
  'taps 2 toilet cold',
]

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

/** What the 3D view says about its streams: how warm, whether they move, and their colour. */
const streams = () => page.locator('#flows-in-3d')
const equipment = () => page.locator('#equipment-in-3d')
const system = () => page.locator('.systems').getByRole('button', { name: 'Water' })
const supply = () => page.locator('#right').getByRole('switch', { name: 'Water supply' })

const moving = (name: string) => new RegExp(`${name}: water at \\S+ °C, moving`)
const still = (name: string) => new RegExp(`${name}: water at \\S+ °C, standing still`)

test('follows the water from the street to every tap', async () => {
  await system().click()
  await expect(page.locator('.legend')).toHaveText(/^\s*5 to 60 °C\s*$/)
  // It is midnight, and nobody is there.
  await expect(system()).toContainText('0.0 l/min')
  await expect(streams()).toHaveText(still('water main 1 main'))
  await expect(streams()).toHaveText(moving('circulation pipe'))
  await expect(equipment()).toContainText(/Hot water station: [^.]*water meter standing still/)
  // Only the tap water is shown, and no water of the heating.
  await expect(streams()).not.toContainText('radiator')
  await expect(streams()).not.toContainText('district heating 1')

  await sendToCore(
    page,
    ...TAPS.map((point) => ({ type: 'change-physically', point, value: true }) as const),
  )
  for (const name of RUNS) await expect(streams()).toHaveText(moving(name))
  await expect(equipment()).toContainText(/Hot water station: [^.]*water meter turning/)
  await expect(equipment()).toContainText(
    'kitchen running, basin running at 2 of 2, toilet running at 2 of 2.',
  )
  await expect(system()).toContainText(/[1-9]\d\.\d l\/min/)
})

test('shuts the supply, and the flow stops from the street and at every tap', async () => {
  await expect(supply()).toBeChecked()
  await supply().click()
  await expect(supply()).not.toBeChecked()
  expect((await readFromCore(page, SUPPLY))?.true_value).toBe(false)

  for (const name of RUNS) await expect(streams()).toHaveText(still(name))
  await expect(system()).toContainText('0.0 l/min')
  await expect(page.locator('#right')).toContainText('Valve shut')
  await expect(equipment()).toContainText(/Hot water station: [^.]*water meter standing still/)
  await expect(equipment()).toContainText(
    'kitchen not running, basin not running, toilet not running.',
  )
  await expect(equipment()).not.toContainText(/(kitchen|basin|toilet) running/)
})

test('opens it again, and the taps run', async () => {
  await supply().click()
  await expect(supply()).toBeChecked()
  for (const name of RUNS) await expect(streams()).toHaveText(moving(name))
  expect((await readFromCore(page, SUPPLY))?.true_value).toBe(true)
})

test('tells of the hot water station and the water that was used', async () => {
  await page
    .locator('#equipment-labels button', { hasText: 'Hot water station' })
    .dispatchEvent('click')
  const panel = page.locator('#right')
  await expect(panel.getByRole('heading', { name: 'Hot water station' })).toBeVisible()
  await expect(panel.getByRole('switch', { name: 'Water supply open' })).toBeChecked()
  await expect(panel).toContainText('Water used, last 24 hours')
  const chart = panel.getByRole('img', { name: /water used in each hour/ })
  await expect(chart.locator('.bars path').last()).toBeVisible({ timeout: 60_000 })
  await chart.focus()
  await page.keyboard.press('ArrowLeft')
  await expect(panel.locator('.chart.hours .tip')).toHaveText(/^\d\d:00–\d\d:00 \d+ l$/)

  await panel.getByRole('tab', { name: 'How it works' }).click()
  await expect(panel).toContainText('Its wheel turns as fast as the water flows.')
})

test('has no errors on the page', () => {
  expect(problems).toEqual([])
})

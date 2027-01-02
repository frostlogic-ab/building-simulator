import { cp, mkdtemp, readFile, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect as usual, test, type ElectronApplication, type Page } from '@playwright/test'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'parallel', timeout: 180_000 })
const expect = usual.configure({ timeout: 30_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')

let folder: string
let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeEach(async () => {
  problems.length = 0
  folder = await mkdtemp(join(tmpdir(), 'bsim-borehole-'))
})

test.afterEach(async () => {
  await app.close()
  await rm(folder, { recursive: true, force: true, maxRetries: 10 })
})

/** Starts the app with the building in a folder, or with the start page when that is empty. */
async function open(building: string): Promise<void> {
  app = await launchApp({
    BSIM_BUILDING: building,
    BSIM_BUILDINGS_FOLDER: join(folder, 'buildings'),
    BSIM_USER_FOLDER: join(folder, 'user'),
  })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
}

const isDrawn = () =>
  expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
const lookAt = (name: string) => page.locator('.look-at').getByRole('button', { name, exact: true })
const panel = () => page.getByRole('complementary', { name: 'Details' })
const message = () => page.locator('.message')
const connections = () => panel().getByRole('region', { name: 'Connections' })
const streams = () => page.locator('#flows-in-3d')
const picture = (name: string) =>
  page.screenshot({ path: test.info().outputPath(`${name}.png`), animations: 'disabled' })
const measured = async (point: string) => Number((await readFromCore(page, point))?.measured)

test('is turned on in the start page, and the store opens and runs with it', async () => {
  await open('')
  await page.locator('.card').filter({ hasText: 'Supermarket' }).click()
  const option = page.getByRole('switch', { name: 'Borehole cooling' })
  await expect(option).not.toBeChecked()
  await page.getByText('Borehole cooling', { exact: true }).click()
  await expect(option).toBeChecked()
  await picture('option')
  await page.getByRole('textbox', { name: 'Name' }).fill('My store')
  await page.getByRole('button', { name: 'Start building' }).click()
  await isDrawn()

  // The copy has the boreholes, and its BMS knows them.
  const copy = join(folder, 'buildings/My store')
  expect(await readFile(join(copy, 'equipment.json'), 'utf8')).toContain('"borehole-field"')
  expect(await readFile(join(copy, 'bms/devices/bf-1.json'), 'utf8')).toContain('BF-1')

  await page.locator('.systems').getByRole('button', { name: 'Refrigeration' }).click()
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  // The refrigerant is warmer than the rock, so the pump starts.
  await expect.poll(() => measured('bf-1/brine-flow'), { timeout: 90_000 }).toBeGreaterThan(3)
  await expect.poll(() => measured('bf-1/heat'), { timeout: 90_000 }).toBeGreaterThan(1)
  await expect(streams()).toHaveText(/bf 1 boreholes: water at \S+ °C, moving at 0\.[1-9]/)
  await sendToCore(page, { type: 'set-mode', mode: { type: 'live' } })
  await picture('ground')

  await lookAt('BF-1 Borehole field').click()
  await expect(panel().getByRole('heading', { name: 'Borehole field' })).toBeVisible()
  await expect(panel()).not.toContainText('Not connected')
  await picture('borehole-field')
  expect(problems).toEqual([])
})

test('is placed from the library in an office, and connected to a CO₂ plant there', async () => {
  const office = join(folder, 'office')
  await cp(OFFICE, office, { recursive: true })
  await open(office)
  await isDrawn()
  await page
    .getByRole('group', { name: 'Show floors up to' })
    .getByRole('button', { name: 'Basement', exact: true })
    .click()

  /** Places it in the middle of the largest room there, or so many steps in front of that. */
  const place = async (name: RegExp, steps: number) => {
    await page.getByRole('button', { name: 'Add equipment' }).click()
    const library = page.getByRole('region', { name: 'Add equipment' })
    await library.getByRole('button', { name }).click()
    await expect(page.locator('#placing')).toBeVisible()
    for (let i = 0; i < steps; i += 1) await page.keyboard.press('ArrowDown')
    await page.keyboard.press('Enter')
  }

  // The office has a plant for its cold rooms, but that one has no connection for extra cooling.
  await place(/^CO₂ refrigeration plant/, 0)
  await expect(panel().getByRole('heading', { name: 'CO₂ refrigeration plant' })).toBeVisible()
  await place(/^Borehole field/, 14)
  await expect(panel().getByRole('heading', { name: 'Borehole field' })).toBeVisible()
  await expect(message()).toContainText('Borehole field does nothing until it is connected.')
  await expect(connections()).toContainText(
    'It does nothing until it is connected to refrigerant in and refrigerant out.',
  )

  // The plant's own connection for this comes first.
  const [from, to] = [/\/extra-cooling-out$/, /\/extra-cooling-in$/]
  await expect(connections().getByLabel('Refrigerant in')).toHaveValue(from)
  await expect(connections().getByLabel('Refrigerant out')).toHaveValue(to)
  await connections().getByRole('button', { name: 'Connect' }).click()
  // The plant itself has no cabinets yet.
  await expect(message()).toContainText('Borehole field is connected to')
  await expect(message()).toContainText('does nothing until CO₂ refrigeration plant is connected.')
  await expect(connections()).toContainText(
    'It does nothing until CO₂ refrigeration plant is connected.',
  )
  await expect(connections().getByLabel('Refrigerant in')).toHaveValue(from)
  await expect(connections().getByLabel('Refrigerant out')).toHaveValue(to)
  await expect(page.locator('#equipment-in-3d')).toContainText('Borehole field')
  await picture('office')

  // The rest of the office goes on.
  const before = await readFromCore(page, 'room-unit-6/room-temperature')
  expect(before?.true_value).toBeGreaterThan(5)
  expect(problems).toEqual([])
})

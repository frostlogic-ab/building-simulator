import { cpSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { Command } from '../src/shared/api'
import { goToTime } from './core-clock'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped. Drawing takes a while
// on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 180_000 })

const ONE_ROOM = join(import.meta.dirname, '../../buildings/one-room')
const NOT_CONNECTED = 'Not connected'

let app: ElectronApplication
let page: Page
/** A copy without a BMS, which would start the ventilation at three. */
let building: string
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  building = join(mkdtempSync(join(tmpdir(), 'bsim-library-')), 'one-room')
  cpSync(ONE_ROOM, building, { recursive: true, filter: (path) => path !== join(ONE_ROOM, 'bms') })
  app = await launchApp({ BSIM_BUILDING: building })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  // The room is a little too cold for its setpoint, so that a radiator will open its valve. Without
  // ventilation, nothing else warms it.
  await sendToCore(
    page,
    { type: 'write', point: 'ahu-1/auto', value: false },
    { type: 'write', point: 'room-unit-1/setpoint', value: 26 },
  )
  await goToTime(page, '2026-01-12T02:00')
})

test.afterAll(async () => {
  await app.close()
  rmSync(join(building, '..'), { recursive: true, force: true, maxRetries: 5 })
})

const panel = () => page.getByRole('complementary', { name: 'Details' })
const message = () => page.locator('.message')
const status = () => panel().locator('.status')
const lookAt = (name: string) => page.locator('.look-at').getByRole('button', { name, exact: true })
const streams = () => page.locator('#flows-in-3d')
const connections = () => panel().getByRole('region', { name: 'Connections' })
const undo = () => page.getByRole('button', { name: 'Undo' })
const run = (speed: 60 | 600): Command => ({ type: 'set-mode', mode: { type: 'fast', speed } })
const PAUSE: Command = { type: 'set-mode', mode: { type: 'paused' } }

async function roomTemperature(): Promise<number> {
  return Number((await readFromCore(page, 'room-unit-1/room-temperature'))?.true_value)
}

test('says of a radiator how large it is and what it must be connected to', async () => {
  await page.getByRole('button', { name: 'Add equipment' }).click()
  const heating = page
    .getByRole('region', { name: 'Add equipment' })
    .getByRole('group', { name: 'Heating' })
  const radiator = heating.getByRole('button', { name: /^Radiator/ })
  await expect(radiator).toHaveText(/1\.5 kW Connect to heating supply and heating return$/)
  await radiator.click()
  // It begins in the middle of the room.
  await page.keyboard.press('Enter')
})

test('shows it as not connected, and it does nothing', async () => {
  await expect(lookAt('Radiator')).toHaveAttribute('aria-pressed', 'true')
  await expect(status()).toHaveText(NOT_CONNECTED)
  await expect(message()).toContainText('Radiator does nothing until it is connected.')
  await expect(connections()).toContainText(
    'It does nothing until it is connected to heating supply and heating return.',
  )
  await expect(streams()).not.toContainText('radiator 1')

  const before = await roomTemperature()
  await sendToCore(page, run(600))
  await expect.poll(roomTemperature, { timeout: 60_000 }).toBeLessThan(before - 0.2)
  await sendToCore(page, PAUSE)
  await expect(status()).toHaveText(NOT_CONNECTED)
})

test('suggests the nearest place for each port, and lets the user choose another one', async () => {
  const supply = connections().getByLabel('Heating supply')
  const lengths = async () => {
    const texts = await supply.locator('option').allTextContents()
    return texts.map((text) => Number(/ (\d+\.\d) m$/.exec(text)?.[1]))
  }
  await expect(supply.locator('option')).toHaveCount(2)
  const [near = NaN, far = NaN] = await lengths()
  expect(near).toBeGreaterThan(1)
  expect(far).toBeGreaterThanOrEqual(near)
  await expect(supply).toHaveValue(/^(heat-source-1\/supply|shut-off-valve-1\/outlet)$/)
  await expect(connections().getByLabel('Heating return')).toHaveValue('heat-source-1/return')
  // Behind the valve, which can shut it.
  await supply.selectOption('shut-off-valve-1/outlet')
  await connections().getByRole('button', { name: 'Connect' }).click()
  await expect(message()).toHaveText(
    'Radiator is connected to Heating shut-off valve (outlet) and Heating water (return).',
  )
  await expect(status()).not.toHaveText(NOT_CONNECTED)
  await expect(supply).toHaveValue('shut-off-valve-1/outlet')
})

test('has water that flows through it, and warms the room', async () => {
  const before = await roomTemperature()
  await sendToCore(page, run(60))
  for (const name of ['radiator 1 heating supply pipe', 'radiator 1 radiator']) {
    await expect(streams()).toContainText(new RegExp(`${name}: water at \\S+ °C, moving`), {
      timeout: 90_000,
    })
  }
  await sendToCore(page, run(600))
  await expect.poll(roomTemperature, { timeout: 90_000 }).toBeGreaterThan(before + 1)
  await sendToCore(page, PAUSE)
})

test('is replaced by a larger one, which keeps its pipes', async () => {
  const button = panel().getByRole('button', { name: 'Replace', exact: true })
  await button.click()
  const power = panel().getByLabel('Power, kW')
  await expect(power).toHaveValue('1.5')
  await power.fill('3')
  await panel().getByRole('button', { name: 'Put it in place' }).click()
  await expect(message()).toHaveText('Radiator is replaced. What fits is still connected.')
  await expect(power).toBeHidden()
  await expect(status()).not.toHaveText(NOT_CONNECTED)
  await expect(streams()).toContainText('radiator 1 heating supply pipe')
  await button.click()
  await expect(power).toHaveValue('3')
  await button.click()
  await undo().click()
  await expect(message()).toHaveText('Undone: Radiator 1 power, 3 kW → 1.5 kW')
})

test('goes with its pipes when that is undone', async () => {
  // First the two pipes, which were laid in one change, and then the radiator.
  await undo().click()
  await expect(status()).toHaveText(NOT_CONNECTED)
  await expect(streams()).not.toContainText('radiator 1')
  await undo().click()
  await expect(message()).toHaveText('Undone: Radiator 1, taken away again')
  await expect(lookAt('Radiator')).toHaveCount(0)
  await expect(page.locator('#equipment-in-3d')).not.toContainText('Radiator')
  expect(problems).toEqual([])
})

test('is not connected either when what it is connected to waits', async () => {
  const position = { x_m: 6, y_m: 0.3, z_m: 1 }
  const valve = { id: 'valve-new', name: 'New valve', type: 'shut-off-valve', room: 'room-1' }
  const sizes = { diameter: { value: 15, unit: 'mm' }, kvs: { value: 4, unit: 'm³/h' } }
  const settings = { open: { value: true } }
  await sendToCore(page, {
    type: 'add',
    equipment: { ...valve, position, rotation_deg: 0, sizes, settings },
    connections: [],
  })
  await page.getByRole('button', { name: 'Add equipment' }).click()
  await page.getByRole('button', { name: /^Radiator/ }).click()
  await page.keyboard.press('Enter')
  const supply = connections().getByLabel('Heating supply')
  await expect(supply.locator('option').last()).toHaveText(/^New valve .* not connected itself$/)
  await supply.selectOption('valve-new/outlet')
  await connections().getByRole('button', { name: 'Connect' }).click()
  await expect(message()).toContainText('but does nothing until New valve is connected.')
  await expect(status()).toHaveText(NOT_CONNECTED)
  await expect(connections()).toContainText('It does nothing until New valve is connected.')
  expect(problems).toEqual([])
})

test('works when it is moved to a place that does not wait', async () => {
  await connections().getByLabel('Heating supply').selectOption('heat-source-1/supply')
  await connections().getByRole('button', { name: 'Connect' }).click()
  await expect(message()).toHaveText('Radiator is connected to Heating water (supply).')
  await expect(status()).not.toHaveText(NOT_CONNECTED)
  expect(problems).toEqual([])
})

test('makes place for a deeper type when it is on a wall', async () => {
  // As close to the wall in the south as the app puts it.
  const position = { x_m: 3, y_m: 0.08, z_m: 0.15 }
  const radiator = { id: 'on-wall', name: 'Wall radiator', type: 'radiator', room: 'room-1' }
  const equipment = { ...radiator, position, rotation_deg: 180, sizes: {}, settings: {} }
  await sendToCore(page, { type: 'add', equipment, connections: [] })
  await lookAt('Wall radiator').click()
  await expect(status()).toHaveText(NOT_CONNECTED)
  await panel().getByRole('button', { name: 'Replace', exact: true }).click()
  await panel().getByLabel('Type').selectOption('electric-heater')
  await panel().getByRole('button', { name: 'Put it in place' }).click()
  await expect(message()).toContainText('Wall radiator is replaced.')
  // An electric heater needs no pipes.
  await expect(status()).not.toHaveText(NOT_CONNECTED)
  expect(problems).toEqual([])
})

import { cpSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect as usual, test, type ElectronApplication, type Page } from '@playwright/test'
import type { Command } from '../src/shared/api'
import { goToTime } from './core-clock'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped. Drawing takes a while
// on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 180_000 })

/** The core and the app work out the whole office again after a change, which takes seconds. */
const expect = usual.configure({ timeout: 30_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')
const NAME = 'Ceiling heating panel'

let app: ElectronApplication
let page: Page
/** A copy without a BMS, which would start the ventilation in the morning. */
let building: string
const problems: string[] = []

const run = (speed: 60 | 600): Command => ({ type: 'set-mode', mode: { type: 'fast', speed } })
const PAUSE: Command = { type: 'set-mode', mode: { type: 'paused' } }

test.beforeAll(async () => {
  test.setTimeout(150_000)
  building = join(mkdtempSync(join(tmpdir(), 'bsim-ceiling-panel-')), 'office')
  cpSync(OFFICE, building, { recursive: true, filter: (path) => path !== join(OFFICE, 'bms') })
  app = await launchApp({ BSIM_BUILDING: building })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  // The two radiators of the quiet room are gone and the ventilation is off, so that only the panel
  // can warm it. It is colder there than its setpoint, so that the valve opens.
  await sendToCore(
    page,
    { type: 'write', point: 'ahu-1/auto', value: false },
    { type: 'remove', equipment: 'radiator-8' },
    { type: 'remove', equipment: 'radiator-9' },
    { type: 'write', point: 'room-unit-3/setpoint', value: 25 },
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
const streams = () => page.locator('#flows-in-3d')
const lookAt = (name: string) => page.locator('.look-at').getByRole('button', { name, exact: true })
const connections = () => panel().getByRole('region', { name: 'Connections' })
const slider = (name: string) => panel().getByRole('slider', { name, exact: true })

async function roomTemperature(): Promise<number> {
  return Number((await readFromCore(page, 'room-unit-3/room-temperature'))?.true_value)
}
async function ofPanel(point: string): Promise<number> {
  return Number((await readFromCore(page, `ceiling-panel-1/${point}`))?.true_value)
}

/** The place of the tag of the quiet room in the picture, when the camera stands still. */
async function placeInQuietRoom(): Promise<[number, number]> {
  const systems = page.locator('.systems')
  await systems.getByRole('button', { name: 'Room temperatures' }).click()
  const tag = page.locator('#room-labels button', { hasText: 'Quiet room' })
  await expect(tag).toBeVisible()
  let before = await tag.boundingBox()
  await expect(async () => {
    const [last, now] = [before, await tag.boundingBox()]
    before = now
    expect(last && now && Math.hypot(now.x - last.x, now.y - last.y)).toBeLessThan(0.2)
  }).toPass({ timeout: 30_000, intervals: [400] })
  if (!before) throw new Error('The quiet room is not in the picture')
  await systems.getByRole('button', { name: 'Everything' }).click()
  return [before.x + before.width / 2, before.y + before.height]
}

test('is placed under the ceiling of a room, and does nothing until it is connected', async () => {
  const [x, y] = await placeInQuietRoom()
  await page.getByRole('button', { name: 'Add equipment' }).click()
  const heating = page
    .getByRole('region', { name: 'Add equipment' })
    .getByRole('group', { name: 'Heating' })
  const item = heating.getByRole('button', { name: /^Ceiling heating panel/ })
  await expect(item).toHaveText(/4 m Connect to heating supply and heating return$/)
  await item.click()
  const hint = page.locator('#placing')
  await expect(hint).toBeVisible()
  // The tag is at the front edge of the room, so its floor goes on above it in the picture. Below
  // it is the room on the floor under it.
  let up = 0
  await expect(async () => {
    up = (up + 8) % 160
    await page.mouse.move(x, y - up)
    await expect(hint).toContainText('Click a floor in the building', { timeout: 100 })
  }).toPass({ timeout: 60_000, intervals: [50] })
  await page.mouse.click(x, y - up)

  await expect(lookAt(NAME)).toHaveAttribute('aria-pressed', 'true')
  await expect(panel()).toContainText('Quiet room')
  await expect(status()).toHaveText('Not connected')
  await expect(message()).toContainText(`${NAME} does nothing until it is connected.`)
  await expect(streams()).not.toContainText('ceiling panel 1')
  // Without heat, the room gets colder.
  const before = await roomTemperature()
  await sendToCore(page, run(600))
  await expect.poll(roomTemperature, { timeout: 60_000 }).toBeLessThan(before - 0.1)
  await sendToCore(page, PAUSE)
})

test('is connected to the heating pipes, and its heat falls into the room', async () => {
  await expect(connections().getByLabel('Heating supply')).toHaveValue(/^\S+\/\S+$/)
  await expect(connections().getByLabel('Heating return')).toHaveValue(/^\S+\/\S+$/)
  await connections().getByRole('button', { name: 'Connect' }).click()
  await expect(message()).toContainText(`${NAME} is connected to`)
  await expect(status()).not.toHaveText('Not connected')

  await page.locator('.systems').getByRole('button', { name: 'Heating' }).click()
  await sendToCore(page, run(60))
  await expect(streams()).toContainText(/ceiling panel 1 panel: water at \S+ °C, moving/, {
    timeout: 90_000,
  })
  await expect(streams()).toContainText(
    'Heat falls from ceiling panel 1 panel towards the floor.',
    {
      timeout: 90_000,
    },
  )
  await expect(streams()).not.toContainText('Warm air rises from ceiling panel 1')
})

test('warms the room, and says how warm its plate is and what it gives', async () => {
  await lookAt(NAME).click()
  const before = await roomTemperature()
  await sendToCore(page, run(600))
  await expect.poll(roomTemperature, { timeout: 90_000 }).toBeGreaterThan(before + 0.5)
  await sendToCore(page, PAUSE)
  expect(await ofPanel('plate-temperature')).toBeGreaterThan(35)
  expect(await ofPanel('heat-to-room')).toBeGreaterThan(0.3)

  await panel().getByRole('tab', { name: 'How it works' }).click()
  await expect(panel()).toContainText('It radiates down on people and goods')
  await expect(panel()).toContainText(/Plate temperature\s*\d+\.\d °C/)
  await expect(panel()).toContainText(/Heat to room\s*\d\.\d kW/)
})

test('follows the setpoint of the room, and has the split of its heat', async () => {
  await panel().getByRole('tab', { name: 'Live' }).click()
  await expect(slider('Heat by radiation')).toHaveValue('65')
  await slider('Heat by radiation').fill('85')
  await expect(slider('Heat by radiation')).toHaveValue('85')
  await expect(slider('Room setpoint')).toHaveValue('25')
  await slider('Room setpoint').fill('15')
  await expect
    .poll(async () => (await readFromCore(page, 'room-unit-3/setpoint'))?.commanded)
    .toBe(15)
  // It is warm enough, so the valve shuts.
  await sendToCore(page, run(60))
  await expect.poll(() => ofPanel('heating-valve'), { timeout: 60_000 }).toBeLessThan(1)
  await sendToCore(page, PAUSE)
  expect(problems).toEqual([])
})

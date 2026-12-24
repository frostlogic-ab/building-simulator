import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { OutsideClient } from '../../../tests/slice-1/client.mts'
import { builtProgram } from '../../src/main/core-process'
import { goToTime } from '../core-clock'
import { sendToCore } from '../core-commands'
import { launchApp } from '../launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 240_000 })

const root = join(import.meta.dirname, '../../..')

/** The port of the first device. Below those that the system gives to anyone who asks. */
const PORT = 10_000 + Math.floor(Math.random() * 10_000)

/** Where the pictures for docs/slice-1.md go, if anyone wants them. */
const pictures = process.env['BSIM_PICTURES']

/** The table "Points on the network" in spec section 12. Later slices may add more. */
const POINTS = {
  'ahu-1': [
    ...['outdoor-air', 'after-wheel', 'supply-air', 'extract-air', 'coil-return-water'],
    ...['air-flow', 'supply-fan', 'extract-fan', 'heating-valve', 'dampers'],
    ...['filter-pressure-drop', 'running', 'frost-alarm', 'low-air-flow-alarm', 'filter-alarm'],
    ...['auto', 'supply-air-setpoint', 'fan-speed-setpoint', 'alarm-acknowledge'],
  ],
  'room-unit-1': ['room-temperature', 'setpoint'],
}

let app: ElectronApplication
let page: Page
let folder: string
let client: OutsideClient | undefined

test.beforeAll(async () => {
  test.setTimeout(300_000)
  folder = mkdtempSync(join(tmpdir(), 'bsim-outside-'))
  app = await launchApp({ BSIM_MODBUS_PORT: String(PORT) })
  page = await app.firstWindow()
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 200_000 })
  // At work, when everything has been steady for hours. It stands still there.
  await goToTime(page, '2026-01-12T12:00')
  // The BMS writes the same setpoint whenever it decides again. Here only the client writes.
  await page.evaluate(`window.buildingSimulator.stopBms()`)
  const addresses = join(folder, 'addresses.json')
  const options = ['buildings/one-room', '--format', 'json', '--modbus-port', String(PORT)]
  const list = execFileSync(builtProgram(root, 'bsim-core'), ['addresses', ...options], {
    cwd: root,
  })
  writeFileSync(addresses, list)
  client = await OutsideClient.start(addresses)
})

test.afterAll(async () => {
  client?.stop()
  await app.close()
  rmSync(folder, { recursive: true, force: true, maxRetries: 5 })
})

const panel = () => page.getByRole('complementary', { name: 'Details' })
const lookAt = (name: string) =>
  page.locator('.look-at').getByRole('button', { name, exact: true }).click()
/** What the 3D view says about what can be seen in it. It comes from the shapes on the stage. */
const inPicture = () => page.locator('#equipment-in-3d')

async function picture(name: string): Promise<void> {
  if (!pictures) return
  mkdirSync(pictures, { recursive: true })
  await page.screenshot({ path: join(pictures, `${name}.png`) })
}

test('shows what an unrelated Modbus program writes in 3D, in the panel and in the activity list', async () => {
  if (!client) throw new Error('There is no client')
  // It reads both devices, and gets what the panel shows.
  const unit = await client.read('ahu-1')
  const room = await client.read('room-unit-1')
  expect(Object.keys(unit)).toEqual(expect.arrayContaining(POINTS['ahu-1']))
  expect(Object.keys(room)).toEqual(expect.arrayContaining(POINTS['room-unit-1']))
  await lookAt('Room unit')
  const measured = page.locator('#sensor-labels li').first().locator('b')
  await expect(measured).toHaveText(`${room['room-temperature']?.toFixed(1) ?? ''} °C`)
  expect(room['room-temperature']).toBeGreaterThan(20)

  await lookAt('Air handling unit')
  const setpoint = panel().getByRole('slider', { name: 'Supply air setpoint', exact: true })
  const before = unit['supply-air-setpoint'] ?? NaN
  await expect(setpoint).toHaveAttribute('aria-valuetext', `${before.toFixed(1)} °C`)
  expect(before).toBeGreaterThan(17)
  await expect(inPicture()).toContainText('heating valve partly open')
  await sendToCore(page, { type: 'set-mode', mode: { type: 'live' } })
  await picture('before-the-write')

  const begun = performance.now()
  const { from, reads } = await client.write('ahu-1', 'supply-air-setpoint', 12)
  expect(reads).toBe(12)
  await expect(setpoint).toHaveValue('12', { timeout: 20_000 })
  const inPanel = performance.now() - begun
  // The unit answers: its heating valve closes, which takes a while at 1×.
  await expect(inPicture()).toContainText('heating valve closed', { timeout: 200_000 })
  const in3d = performance.now() - begun
  await picture('after-the-write')

  await lookAt('Whole building')
  const newest = panel().locator('.activity li').first()
  await expect(newest).toContainText(from)
  await expect(newest).toContainText('AHU-1 supply air setpoint')
  await expect(newest).toContainText(`${before.toFixed(1)} °C → 12.0 °C`)
  await picture('activity-list')

  test.info().annotations.push(
    {
      type: 'measured',
      description: `read ${String(Object.keys({ ...unit }).length + Object.keys(room).length)} registers of two devices`,
    },
    {
      type: 'measured',
      description: `${from} wrote ${before.toFixed(1)} → 12.0 °C: in the panel after ${inPanel.toFixed(0)} ms, heating valve closed in 3D after ${(in3d / 1000).toFixed(0)} s, and in the activity list with that address`,
    },
  )
})

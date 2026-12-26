import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { cp } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { AddressList } from '../src/shared/bms-api'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

const ROOM = 'room-unit-1/room-temperature'
const SETPOINT = 'room-unit-1/setpoint'

let app: ElectronApplication
let page: Page
/** A copy, because the test changes the project of the BMS. */
let building: string
const problems: string[] = []

test.beforeAll(async () => {
  building = join(mkdtempSync(join(tmpdir(), 'bsim-bacnet-')), 'one-room')
  await cp(join(import.meta.dirname, '../../buildings/one-room'), building, {
    recursive: true,
    filter: (path) => !path.endsWith('data'),
  })
  app = await launchApp({ BSIM_BUILDING: building })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await page.getByRole('button', { name: 'BMS', exact: true }).click()
  await open('Devices')
})

test.afterAll(async () => {
  await app.close()
  rmSync(join(building, '..'), { recursive: true, force: true, maxRetries: 5 })
})

const bms = () => page.getByRole('region', { name: 'Building management system' })
const open = (name: string) => bms().getByRole('tab', { name }).click()
const row = (name: RegExp) => bms().getByRole('row', { name })
const search = () => bms().getByRole('button', { name: 'Search for devices' })
const found = () => bms().getByRole('form', { name: 'Devices that were found' })
const add = () => found().getByRole('button', { name: 'Add to the BMS' })
const line = (text: RegExp) => bms().getByRole('listitem').filter({ hasText: text }).first()

const addressListOf = (device: string) =>
  JSON.parse(readFileSync(join(building, `bms/devices/${device}.json`), 'utf8')) as AddressList

/** The times of the values that the BMS has stored of a point. */
const storedTimes = (point: string): Promise<number[]> =>
  page.evaluate(`(async () => {
    const { port, key } = await window.buildingSimulator.startBms()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator-bms', key])
    const times = await new Promise((resolve, reject) => {
      socket.addEventListener('close', () => reject(new Error('The BMS has gone')))
      socket.addEventListener('open', () => {
        const command = { type: 'get-trend', point: ${JSON.stringify(point)} }
        socket.send(JSON.stringify({ id: 1, command }))
      })
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data)
        if (message.type === 'refused') reject(new Error(message.reason))
        if (message.type === 'trend') resolve(message.times_ms)
      })
    })
    socket.close()
    return times
  })()`)

test('finds a new device, and leaves it to the user to add it', async () => {
  await expect(row(/^AHU-1.* Modbus TCP 127\.0\.0\.1:\d+ .*Online/)).toBeVisible()
  await expect(row(/^Room unit 1.* Modbus TCP 127\.0\.0\.1:\d+ .*Online/)).toBeVisible()
  await sendToCore(page, {
    type: 'add',
    equipment: {
      id: 'room-unit-2',
      name: 'Room unit by the door',
      type: 'room-unit',
      room: 'room-1',
      position: { x_m: 0.05, y_m: 6, z_m: 1.5 },
      rotation_deg: 90,
      settings: { setpoint: { value: 21, unit: '°C', source: 'The other room unit' } },
    },
    connections: [],
  })

  await search().click()
  await expect(bms().getByRole('status')).toHaveText('1 new device.')
  await expect(found()).toContainText('device 1003')
  await expect(found().getByRole('checkbox', { name: 'Room unit by the door' })).toBeChecked()
  // The BMS has this one, and it works as it is.
  const other = found().getByRole('checkbox', { name: /^Room unit The BMS reads it over Modbus/ })
  await expect(other).not.toBeChecked()
  await expect(row(/^Room unit 2/)).toHaveCount(0)
})

test('adds the device to the BMS, which reads it over BACnet', async () => {
  await add().click()
  const message = page.locator('.message')
  await expect(message).toHaveText('The BMS now has Room unit by the door among its devices.')
  await expect(row(/^Room unit 2.* BACnet\/IP device 1003 \d+\.\d °C Online/)).toBeVisible()
  // The one that nobody chose is as it was.
  await expect(row(/^Room unit 1.* Modbus TCP .*Online/)).toBeVisible()

  const list = addressListOf('room-unit-2')
  expect(list).toMatchObject({ protocol: 'bacnet-ip', device_number: 1003 })
  expect(list.points.map(({ point }) => point)).toContain('room-temperature')

  // It is not new any more.
  await search().click()
  await expect(bms().getByRole('status')).toHaveText('No new device.')
  await expect(found()).toContainText('In the BMS already')
})

test('changes a device from Modbus to BACnet, and goes on with its trends', async () => {
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 600 } })
  await expect.poll(async () => (await storedTimes(ROOM)).length).toBeGreaterThan(20)
  const before = await storedTimes(ROOM)
  const points = addressListOf('room-unit-1').points.map(({ point }) => point)

  await found()
    .getByRole('checkbox', { name: /^Room unit The BMS reads it over Modbus/ })
    .check()
  await add().click()
  await expect(row(/^Room unit 1.* BACnet\/IP device 1002 \d+\.\d °C Online/)).toBeVisible()
  expect(
    addressListOf('room-unit-1')
      .points.map(({ point }) => point)
      .sort(),
  ).toEqual(points.sort())
  // One file for each device, so it was replaced.
  const files = readdirSync(join(building, 'bms/devices')).filter((it) => it.endsWith('.json'))
  expect(files.sort()).toEqual(['ahu-1.json', 'room-unit-1.json', 'room-unit-2.json'])

  await expect
    .poll(async () => (await storedTimes(ROOM)).length)
    .toBeGreaterThan(before.length + 20)
  expect((await storedTimes(ROOM)).slice(0, before.length)).toEqual(before)
  await sendToCore(page, { type: 'set-mode', mode: { type: 'live' } })
})

test('writes a setpoint over BACnet, and lets go of it', async () => {
  await open('Overview')
  const setpoint = () => bms().getByRole('slider', { name: 'Room setpoint' })
  const letGo = () => bms().getByRole('button', { name: 'Let go' })
  await expect(setpoint()).toHaveValue('21')
  await expect(letGo()).toBeHidden()
  await setpoint().fill('23')
  const inDevice = async () => (await readFromCore(page, SETPOINT))?.commanded
  await expect.poll(inDevice, { timeout: 15_000 }).toBe(23)

  // The room unit has a setpoint of its own, which counts again then.
  await letGo().click()
  await expect.poll(inDevice, { timeout: 15_000 }).toBe(21)
  await expect(setpoint()).toHaveValue('21', { timeout: 15_000 })
  await expect(letGo()).toBeHidden()
})

test('shows in the traffic what goes over each protocol', async () => {
  await open('Traffic')
  await expect(line(/Room unit 1 ?ReadProperty AI:1 present-value → \d+\.\d °C/)).toBeVisible({
    timeout: 30_000,
  })
  await expect(line(/AHU-1 ?FC04 read 30001 to 30015 → /)).toBeVisible()
  const dot = (text: RegExp) => line(text).locator('.protocol-dot')
  await expect(dot(/ReadProperty/)).toHaveClass(/bacnet-ip/)
  await expect(dot(/FC04/)).toHaveClass(/modbus-tcp/)
})

test('has no errors', () => {
  expect(problems).toEqual([])
})

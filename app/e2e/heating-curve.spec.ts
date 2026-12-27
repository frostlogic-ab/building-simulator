import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { Command } from '../src/shared/api'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')
const SETPOINT = 'substation-1/supply-setpoint'

let app: ElectronApplication
let page: Page

test.beforeAll(async () => {
  app = await launchApp({ BSIM_BUILDING: OFFICE })
  page = await app.firstWindow()
  await page.getByRole('button', { name: 'BMS' }).click()
  await inCore({ type: 'set-mode', mode: { type: 'fast', speed: 60 } })
})

test.afterAll(async () => {
  await app.close()
})

const bms = () => page.getByRole('region', { name: 'Building management system' })
const open = (name: string) => bms().getByRole('tab', { name }).click()
const slider = (name: string) => bms().getByRole('slider', { name })
const tile = (name: string) => bms().locator('.room-tiles li').filter({ hasText: name })
const curve = () => bms().getByRole('img', { name: /^Heating curve: \d+ °C water at −?\d+ °C$/ })

/**
 * Sends `command` to the core as another program can. Gives `points` as the devices have them, and
 * never as the BMS says.
 */
function inCore(command: Command): Promise<Record<string, number>> {
  return page.evaluate(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    try {
      return await new Promise((resolve, reject) => {
        let points
        let isDone = false
        const end = () => {
          if (!points || !isDone) return
          const values = Object.entries(points).map(([id, it]) => [id, it.commanded])
          resolve(Object.fromEntries(values))
        }
        socket.addEventListener('close', () => reject(new Error('The core has gone')))
        socket.addEventListener('open', () => {
          socket.send(JSON.stringify({ id: 1, command: ${JSON.stringify(command)} }))
        })
        socket.addEventListener('message', ({ data }) => {
          const message = JSON.parse(data)
          if (message.type === 'refused') reject(new Error(message.reason))
          if (message.type === 'accepted') isDone = true
          if (message.type === 'state') points ??= message.points
          end()
        })
      })
    } finally {
      socket.close()
    }
  })()`)
}

/** What a device has now. Setting the speed that the building has already changes nothing. */
const inDevice = async (point: string) =>
  (await inCore({ type: 'set-mode', mode: { type: 'fast', speed: 60 } }))[point] ?? NaN

test('shows the curve with the water that the weather asks for', async () => {
  await expect(curve()).toBeVisible()
  await expect(bms().getByRole('row', { name: /Weather station 1 outdoor/ })).toContainText('°C')
  await expect(bms().getByRole('row', { name: /Substation 1 building supply/ })).toBeVisible()
  // It is 55 °C before the BMS decides, which is for the coldest day.
  await expect.poll(() => inDevice(SETPOINT)).toBeLessThan(50)
  await expect(slider('Shift the curve')).toHaveValue('0')
})

test('changes the setpoint of the substation when the curve is shifted', async () => {
  const before = await inDevice(SETPOINT)
  await slider('Shift the curve').fill('6')
  // The weather changes a little in the meantime.
  await expect.poll(async () => (await inDevice(SETPOINT)) - before).toBeGreaterThan(4)
  expect((await inDevice(SETPOINT)) - before).toBeLessThan(8)
  await expect(slider('Shift the curve')).toHaveValue('6')
  const row = bms().getByRole('row', { name: /Substation 1 building supply/ })
  const onCurve = async () =>
    Number(/: (\d+) °C water/.exec((await curve().getAttribute('aria-label')) ?? '')?.[1])
  // The curve shows whole degrees.
  await expect
    .poll(async () => Math.abs((await onCurve()) - (await inDevice(SETPOINT))))
    .toBeLessThan(1.5)
  await expect(row).not.toContainText('The device has')
})

test('has a tile for each room of the project, and moves every setpoint', async () => {
  // It is Monday at midnight, so the rooms where people work are 2 °C lower.
  await expect(bms().locator('.room-tiles li')).toHaveCount(14)
  await expect(tile('Meeting room')).toContainText('Set to 19.0 °C')
  await expect(tile('District heating room')).toContainText('Set to 15.0 °C')
  await expect(tile('Quiet room')).toContainText(/\d+\.\d °C$/)

  await slider('Move every room setpoint').fill('1.5')
  await expect(tile('Meeting room')).toContainText('Set to 20.5 °C')
  await expect(tile('District heating room')).toContainText('Set to 16.5 °C')
  await expect.poll(() => inDevice('room-unit-1/setpoint')).toBe(20.5)
  await expect.poll(() => inDevice('room-unit-4/setpoint')).toBe(16.5)
})

test('lets the rooms get colder at night', async () => {
  await open('Schedule')
  await expect(bms().getByText('The rooms may cool for the night.')).toBeVisible()
  await expect(slider('Lower at night by')).toHaveValue('2')
  await slider('Lower at night by').fill('3.5')
  await expect.poll(() => inDevice('room-unit-1/setpoint')).toBe(19)
  await open('Overview')
  await expect(tile('Open office 2')).toContainText('Set to 19.0 °C')
  await expect(slider('Shift the curve')).toHaveValue('6')
})

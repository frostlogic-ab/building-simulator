import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { ClockMode, Command, PointValues } from '../src/shared/api'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

const ALARM = 'Frost protection has stopped the air handling unit'
const AT_600X: ClockMode = { type: 'fast', speed: 600 }

let app: ElectronApplication
let page: Page

test.beforeAll(async () => {
  app = await launchApp()
  page = await app.firstWindow()
  await page.getByRole('button', { name: 'BMS' }).click()
})

test.afterAll(async () => {
  await app.close()
})

const bms = () => page.getByRole('region', { name: 'Building management system' })
const open = (name: string) => bms().getByRole('tab', { name }).click()
const power = () => bms().getByRole('switch', { name: 'BMS running' })
const bmsButton = (name: string) => page.getByRole('button', { name, exact: true })

/**
 * Tells the core `commands`, as another program that is connected to it can. Gives what is true in
 * the building once `until` holds, which the page works out from `time` and `value(point)`.
 */
function inCore(
  commands: Command[],
  until = 'true',
): Promise<{ time: string; points: Record<string, PointValues> }> {
  return page.evaluate(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    const commands = ${JSON.stringify(commands)}
    const points = {}
    const value = (point) => {
      const { true_value, measured, commanded } = points[point] ?? {}
      return true_value ?? measured ?? commanded
    }
    let answers = 0
    try {
      return await new Promise((resolve, reject) => {
        socket.addEventListener('close', () => reject(new Error('The core has gone')))
        setTimeout(() => reject(new Error('Not in time: ' + ${JSON.stringify(until)})), 40_000)
        socket.addEventListener('open', () => {
          commands.forEach((command, id) => socket.send(JSON.stringify({ id, command })))
        })
        socket.addEventListener('message', ({ data }) => {
          const message = JSON.parse(data)
          if (message.type === 'refused') reject(new Error(message.reason))
          if (message.type === 'accepted') answers += 1
          if (message.type !== 'state') return
          Object.assign(points, message.points)
          const { time } = message
          if (answers === commands.length && (${until})) resolve({ time, points })
        })
      })
    } finally {
      socket.close()
    }
  })()`)
}

test('shows what the BMS reads from both devices', async () => {
  await expect(power()).toBeChecked()
  await expect(bms().getByRole('row', { name: /AHU-1 supply air .*°C .*Online/ })).toBeVisible()
  await open('Devices')
  await expect(bms().getByRole('row', { name: /AHU-1 .*Modbus TCP .*Online/ })).toBeVisible()
  await expect(bms().getByRole('row', { name: /Room unit 1 .*Online/ })).toBeVisible()
  await open('Overview')
})

test('changes the setpoint of the room, also in the device', async () => {
  const slider = bms().getByRole('slider', { name: 'Room setpoint' })
  await slider.fill('22.5')
  const room = bms().getByRole('row', { name: /room temperature/ })
  await expect(room).toContainText('22.5 °C')
  await inCore([{ type: 'set-mode', mode: AT_600X }], "value('room-unit-1/setpoint') === 22.5")
  await expect(room).not.toContainText('The device has')
  await expect(slider).toHaveValue('22.5')
})

test('changes the schedule', async () => {
  await open('Schedule')
  const day = (name: string) => bms().getByRole('button', { name })
  await expect(day('Monday, open from 07:00 to 19:00')).toBeVisible()
  await bms().getByRole('slider', { name: 'Start', exact: true }).fill('8')
  await expect(day('Tuesday, open from 08:00 to 19:00')).toBeVisible()
  await day('Saturday, closed').click()
  await expect(day('Saturday, open from 08:00 to 19:00')).toHaveAttribute('aria-pressed', 'true')
})

test('draws the stored values of the chosen point', async () => {
  await open('Trends')
  await expect(bms().getByRole('img', { name: /room temperature, last 24 hours/ })).toBeVisible()
  await bms().getByLabel('Point').selectOption('AHU-1 outdoor air')
  const trend = bms().getByRole('img', { name: 'AHU-1 outdoor air, last 24 hours' })
  await expect(trend).toBeVisible()
  await trend.press('ArrowLeft')
  await expect(bms().locator('.tip')).toHaveText(/^\d\d:\d\d −\d+\.\d °C$/)
})

test('shows the alarm after a frost trip, and acknowledges it', async () => {
  await expect(bmsButton('BMS')).toBeVisible()
  await inCore([{ type: 'set-mode', mode: { type: 'batch' } }], "time >= '2026-01-12T09:00'")
  await inCore(
    [
      { type: 'set-mode', mode: AT_600X },
      { type: 'set-hand', point: 'ahu-1/heating-valve', value: 0 },
      { type: 'set-hand', point: 'ahu-1/wheel', value: 0 },
    ],
    "value('ahu-1/frost-alarm') === true",
  )
  await expect(bmsButton('BMS 1 open alarm')).toBeVisible()
  await open('Alarms')
  const alarm = bms().getByRole('listitem').filter({ hasText: ALARM })
  await expect(alarm).toContainText(/Mon 12 Jan, \d\d:\d\d, still active/)

  // The unit does not start again before a person has seen the alarm.
  const { points } = await inCore([
    { type: 'set-auto', point: 'ahu-1/heating-valve' },
    { type: 'set-auto', point: 'ahu-1/wheel' },
  ])
  expect(points['ahu-1/running']?.measured).toBe(false)
  await alarm.getByRole('button', { name: 'Acknowledge' }).click()
  await expect(bmsButton('BMS')).toBeVisible()
  await inCore([], "value('ahu-1/running') === true && value('ahu-1/frost-alarm') === false")
  await expect(alarm).toHaveCount(0)
})

test('stops the BMS while the unit carries on, and starts it again', async () => {
  await power().click()
  await expect(power()).not.toBeChecked()
  await expect(bms().getByText('Equipment carries on with its last settings.')).toBeVisible()
  await expect(bms().getByText(/^Last known values, from Mon 12 Jan, \d\d:\d\d$/)).toBeVisible()
  await open('Overview')
  await expect(bms().getByRole('row', { name: /supply air .*°C .*Last known/ })).toBeVisible()
  await expect(bms().getByRole('slider', { name: 'Room setpoint' })).toBeDisabled()

  // The schedule would stop the unit in the evening, but nobody follows it any more.
  const { points } = await inCore(
    [{ type: 'set-mode', mode: { type: 'batch' } }],
    "time >= '2026-01-12T20:00'",
  )
  await inCore([{ type: 'set-mode', mode: AT_600X }])
  expect(points['ahu-1/running']?.measured).toBe(true)
  await expect(power()).not.toBeChecked()

  await power().click()
  await expect(power()).toBeChecked()
  await expect(bms().getByRole('row', { name: /supply air .*°C .*Online/ })).toBeVisible()
  await inCore([], "value('ahu-1/running') === false")
})

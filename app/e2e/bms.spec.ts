import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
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

test('shows the colour of the temperature beside the value of each room', async () => {
  const tile = bms().locator('.room-tiles li')
  await expect(tile).toHaveText(/\d+\.\d °C$/)
  await expect(tile.locator('i')).toBeVisible()
  const colour = await page.evaluate<string>(
    `getComputedStyle(document.querySelector('.room-tiles i')).backgroundColor`,
  )
  // Without a colour it would be see-through: rgba(0, 0, 0, 0).
  const [red = 0, , blue = 0, opacity = 1] = colour.match(/[\d.]+/g)?.map(Number) ?? []
  expect(opacity).toBe(1)
  // The room is at about 21 °C, which is yellow.
  expect(red - blue).toBeGreaterThan(40)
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

  // The trends stay too, also those that nobody had looked at.
  await open('Trends')
  for (const point of ['AHU-1 supply air', 'AHU-1 heating valve']) {
    await bms().getByLabel('Point').selectOption(point)
    await expect(bms().getByRole('img', { name: `${point}, last 24 hours` })).toBeVisible()
  }
  await expect(bms().getByText(/^Last known values, from/)).toBeVisible()
  await open('Overview')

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

test('offers the setpoint also when the BMS tells late how it controls the room', async () => {
  let isFirst = true
  await page.routeWebSocket(/./, (socket) => {
    const server = socket.connectToServer()
    server.onMessage((data) => {
      const message = JSON.parse(String(data)) as { type: string; control?: unknown }
      const { control, ...others } = message
      if (message.type !== 'state' || !control || !isFirst) {
        socket.send(data)
        return
      }
      isFirst = false
      socket.send(JSON.stringify(others))
      setTimeout(() => {
        socket.send(JSON.stringify({ ...others, control }))
      }, 1000)
    })
  })
  await page.reload()
  await page.getByRole('button', { name: 'BMS' }).click()
  await expect(bms().getByRole('row', { name: /supply air .*°C/ })).toBeVisible()
  expect(isFirst).toBe(false)
  await expect(bms().getByRole('slider', { name: 'Room setpoint' })).toBeEnabled()
})

test('says why the BMS has ended when it finds a mistake after its start', async () => {
  // The app keeps its copy of the BMS project here, because the devices have free ports.
  const folder = mkdtempSync(join(tmpdir(), 'bsim-e2e-'))
  const other = await launchApp({ TEMP: folder, TMP: folder, TMPDIR: folder })
  try {
    const window = await other.firstWindow()
    await window.getByRole('button', { name: 'BMS' }).click()
    const running = window.getByRole('switch', { name: 'BMS running' })
    await expect(running).toBeChecked()
    await expect(running).toBeEnabled({ timeout: 15_000 })
    // Keeps what the window of the system would say. Nobody is there to close it.
    await other.evaluate(({ dialog }) => {
      dialog.showMessageBox = (...args: unknown[]) => {
        Object.assign(globalThis, { shown: args.at(-1) })
        return Promise.resolve({ response: 0, checkboxChecked: false })
      }
    })
    const shown = () => other.evaluate(() => (globalThis as { shown?: unknown }).shown)

    await running.click()
    await expect(running).not.toBeChecked()
    await expect(running).toBeEnabled()
    expect(await shown()).toBeUndefined()

    const copy = readdirSync(folder).find((name) => name.startsWith('building-simulator-bms-'))
    const file = join(folder, copy ?? '', 'control.json')
    writeFileSync(file, readFileSync(file, 'utf8').replace(/"gain": \d+/, '"gain": 0'))
    await running.click()
    await expect.poll(shown).toMatchObject({
      message: 'The BMS has stopped unexpectedly',
      detail: expect.stringContaining('gain'),
    })
    await expect(running).not.toBeChecked()
  } finally {
    await other.close()
    rmSync(folder, { recursive: true, force: true, maxRetries: 5 })
  }
})

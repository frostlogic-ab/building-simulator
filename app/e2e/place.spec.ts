import { execFile, execFileSync } from 'node:child_process'
import { once } from 'node:events'
import { cpSync, existsSync, mkdtempSync, readdirSync, rmSync } from 'node:fs'
import { connect } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { promisify } from 'node:util'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { builtProgram } from '../src/main/core-process'
import type { Command, Model, PointValues } from '../src/shared/api'
import { goToTime } from './core-clock'
import { sendToCore } from './core-commands'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped. Drawing takes a while
// on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

const root = join(import.meta.dirname, '../..')
const original = join(root, 'buildings/one-room')
const HEATER = 'electric-heater-1'

/** The port of the first device. Below those that the system gives to anyone who asks. */
const PORT = 10_000 + Math.floor(Math.random() * 10_000)
/** The two devices of the building have the first ports, so the heater gets this one. */
const HEATER_PORT = PORT + 2

let app: ElectronApplication
let page: Page
/** A copy, because the test changes the project of the BMS. */
let building: string
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  building = join(mkdtempSync(join(tmpdir(), 'bsim-place-')), 'one-room')
  cpSync(original, building, { recursive: true, filter: (path) => !path.includes('trends.sqlite') })
  // The BMS project has the usual ports, which another test may use.
  const devices = join(building, 'bms/devices')
  const options = ['--protocol', 'modbus-tcp', '--modbus-port', String(PORT), '--out', devices]
  execFileSync(builtProgram(root, 'bsim-core'), ['addresses', building, ...options])

  app = await launchApp({ BSIM_BUILDING: building, BSIM_MODBUS_PORT: String(PORT) })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  // At work, when everything has been steady for hours. It stands still there.
  await goToTime(page, '2026-01-12T12:00')
})

test.afterAll(async () => {
  await app.close()
  rmSync(join(building, '..'), { recursive: true, force: true, maxRetries: 5 })
})

const panel = () => page.getByRole('complementary', { name: 'Details' })
const message = () => page.locator('.message')
const hint = () => page.locator('#placing')
const slider = (name: string) => panel().getByRole('slider', { name, exact: true })
const lookAt = (name: string) => page.locator('.look-at').getByRole('button', { name, exact: true })
const inPicture = () => page.locator('#equipment-in-3d')

/** The building as the core tells it to a program that connects now. */
function inCore(): Promise<{ model: Model; points: Record<string, PointValues> }> {
  return page.evaluate(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    const seen = await new Promise((resolve, reject) => {
      let model
      socket.addEventListener('close', () => reject(new Error('The core has gone')))
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data)
        if (message.type === 'model') model = message
        if (message.type === 'state') resolve({ model, points: message.points })
      })
    })
    socket.close()
    return seen
  })()`)
}

const heaterInCore = async () => (await inCore()).model.equipment.find(({ id }) => id === HEATER)

/** Reads registers of a device over Modbus TCP, with function 3 or 4. */
async function readRegisters(port: number, fn: 3 | 4, first: number, count: number) {
  const socket = connect(port, '127.0.0.1')
  try {
    await once(socket, 'connect')
    const request = Buffer.alloc(12)
    // Transaction 1, protocol 0, 6 more bytes. Then unit 1 and the function.
    for (const [i, word] of [1, 0, 6, 0x0100 + fn, first, count].entries()) {
      request.writeUInt16BE(word, i * 2)
    }
    socket.write(request)
    const [answer] = (await once(socket, 'data')) as [Buffer]
    expect(answer.readUInt8(7)).toBe(fn)
    return Array.from({ length: count }, (_, i) => answer.readInt16BE(9 + 2 * i))
  } finally {
    socket.destroy()
  }
}

async function pick(name: RegExp): Promise<void> {
  await page.getByRole('button', { name: 'Add equipment' }).click()
  await page.getByRole('region', { name: 'Add equipment' }).getByRole('button', { name }).click()
  await expect(hint()).toBeVisible()
}

const CAN_STAND = 'Click a floor in the building'
const IN_WALL = 'There is a wall here'
const NO_FLOOR = 'Point at the floor of a room'

/** Moves the pointer over the picture, and gives a place for each thing that the app then says. */
async function placesInPicture(): Promise<Map<string, { x: number; y: number }>> {
  const { width, height } = await page.evaluate<{ width: number; height: number }>(
    '({ width: innerWidth, height: innerHeight })',
  )
  const places = new Map<string, { x: number; y: number }>()
  const wanted = [CAN_STAND, IN_WALL, NO_FLOOR]
  // Between the panels, from the bottom to the top.
  for (let y = height - 170; y > 70; y -= 12) {
    for (let x = 230; x < width - 350; x += 40) {
      await page.mouse.move(x, y)
      const said = (await hint().textContent()) ?? ''
      const which = wanted.find((text) => said.startsWith(text))
      if (which) places.set(which, places.get(which) ?? { x, y })
    }
    if (places.size === wanted.length) break
  }
  return places
}

test('offers what is marked as placeable, and Escape cancels', async () => {
  const add = page.getByRole('button', { name: 'Add equipment' })
  await add.click()
  const library = page.getByRole('region', { name: 'Add equipment' })
  await expect(library.locator('.items button')).toHaveText([
    /^Ceiling heating panel 4 m Connect to heating supply and heating return$/,
    /^Electric heater 2 kW, thermostat$/,
    /^Radiator 1.5 kW Connect to heating supply and heating return$/,
    /^Taps 1 pcs Connect to cold water and hot water$/,
    ...['With doors, 1.25 m', 'With doors, 2.5 m', 'With doors, 3.75 m', 'Open, 2.5 m']
      .concat('Open, 3.75 m', 'For meat, with doors, 2.5 m')
      .map((it) => `Chilled cabinet ${it} Connect to liquid and gas`),
    ...['1.25 m', '2.5 m', '3.75 m'].map((it) => `Deli counter ${it} Connect to liquid and gas`),
    ...['2.5 m', '3.75 m', '5 m'].map((it) => `Freezer island ${it} Connect to liquid and gas`),
    ...['1 door, 0.6 m', '2 doors, 1.2 m', '3 doors, 1.8 m'].map((it) => `Plug-in cabinet ${it}`),
    ...['2 doors, 1.56 m', '3 doors, 2.34 m', '5 doors, 3.9 m'].map(
      (it) => `Tall freezer ${it} Connect to liquid and gas`,
    ),
    /^Borehole field 60 kW Connect to refrigerant in and refrigerant out$/,
    ...['Cold room, 3 kW', 'Cold room, 6 kW', 'Meat storage, 3 kW']
      .concat('Freezer room, 3 kW', 'Freezer room, 5 kW')
      .map((it) => `Ceiling cooler ${it} Connect to liquid and gas`),
    /^Chilled beam 2.4 m Connect to cold water supply and cold water return$/,
    /^CO₂ refrigeration plant 23 m³\/h Connect to chilled gas, frozen gas, liquid, hot gas and cooled gas$/,
    /^Room cooler 8 kW Connect to cold water supply and cold water return$/,
    /^Server rack 12 kW$/,
    /^Weather station\s+Stands outside the rooms/,
    /^Smart heater \(C\) Example, 2 kW$/,
    /^Smart heater \(Modbus\) Example, 2 kW$/,
    /^Smart heater \(Python\) Example, 2 kW$/,
  ])
  await expect(library.getByRole('group', { name: 'Heating' }).getByRole('button')).toHaveCount(3)
  await expect(library.getByRole('button', { name: 'Weather station' })).toBeDisabled()
  await page.keyboard.press('Escape')
  await expect(library).toBeHidden()
  await expect(add).toBeFocused()

  await pick(/^Electric heater/)
  await expect(library).toBeHidden()
  await expect(hint()).toHaveText(`${CAN_STAND} to place it. Esc cancels.`)
  await page.keyboard.press('Escape')
  await expect(hint()).toBeHidden()
  expect(await heaterInCore()).toBeUndefined()
})

test('cannot be placed outside a room or inside a wall', async () => {
  await pick(/^Electric heater/)
  const places = await placesInPicture()
  for (const refused of [IN_WALL, NO_FLOOR]) {
    const at = places.get(refused)
    if (!at) throw new Error(`"${refused}" was said nowhere`)
    await page.mouse.click(at.x, at.y)
    // It still waits for a place.
    await expect(hint()).toContainText(refused)
  }
  expect(await heaterInCore()).toBeUndefined()
  await page.keyboard.press('Escape')

  // The building refuses it too, whoever asks.
  const { model } = await inCore()
  const [room] = model.rooms
  if (!room) throw new Error('There is no room')
  const at = (x_m: number, y_m: number): Command => ({
    type: 'add',
    equipment: {
      id: HEATER,
      name: 'Heater',
      type: 'electric-heater',
      room: room.id,
      position: { x_m, y_m, z_m: 0 },
      rotation_deg: 0,
    },
    connections: [],
  })
  await expect(sendToCore(page, at(-2, 4))).rejects.toThrow(/outside the room/)
  await expect(sendToCore(page, at(6, 0.05))).rejects.toThrow(/stand in a wall/)
  expect(await heaterInCore()).toBeUndefined()
})

test('places the heater, and no other value jumps', async () => {
  // As in core/tests/live_changes.rs, which explains them: what half a second can do at most.
  const ROOM = ((2000 + 4000) * 0.5) / 325_000
  const WATER = (4000 * 0.5) / 4180
  const MOTOR = (100 * 0.5) / 60 + 1e-9
  const COMMAND = 4

  const before = await inCore()
  await pick(/^Electric heater/)
  const place = (await placesInPicture()).get(CAN_STAND)
  if (!place) throw new Error('It can stand nowhere')
  await page.mouse.move(place.x, place.y)
  await page.mouse.click(place.x, place.y)
  await expect(hint()).toBeHidden()
  await expect(lookAt('Electric heater')).toHaveAttribute('aria-pressed', 'true')
  await expect(panel().getByRole('heading', { name: 'Electric heater' })).toBeVisible()

  // Time stands still, so nothing at all may have changed but the heater.
  const placed = await inCore()
  const others = (points: Record<string, PointValues>) =>
    Object.fromEntries(Object.entries(points).filter(([id]) => !id.startsWith(HEATER)))
  expect(others(placed.points)).toEqual(before.points)
  await sendToCore(page, { type: 'set-mode', mode: { type: 'step' } })
  const after = await inCore()

  const kinds = new Map(before.model.points.map((point) => [point.id, point.kind]))
  let compared = 0
  for (const [id, old] of Object.entries(before.points)) {
    const now = after.points[id] ?? {}
    // Without a chilled beam, the sensor for its surface hangs in the air.
    const limit = /room-temperature|cold-surface|extract-air/.test(id)
      ? ROOM
      : // At 21 °C, air that gets 1 K warmer has about 3% less relative humidity.
        id === 'room-unit-1/humidity'
        ? 5 * ROOM
        : id === 'ahu-1/coil-return-water'
          ? WATER
          : kinds.get(id) === 'actuator'
            ? MOTOR
            : // The air in the unit follows the wheel and the coil, which hold heat as well.
              /supply-air$|after-wheel/.test(id)
              ? ROOM
              : 0
    for (const [version, most] of [
      ['true_value', limit],
      ['commanded', COMMAND],
    ] as const) {
      const [a, b] = [old[version], now[version]]
      if (typeof a !== 'number' || typeof b !== 'number') {
        expect(b, `${id} ${version}`).toEqual(a)
        continue
      }
      compared += 1
      expect(Math.abs(b - a), `${id} ${version}: ${String(a)} to ${String(b)}`).toBeLessThanOrEqual(
        most + 1e-9,
      )
    }
  }
  expect(compared).toBeGreaterThan(12)

  const { sides, size, position } = after.model.rooms[0] ?? {}
  expect(sides && size && position).toBeTruthy()
  const heater = after.model.equipment.find(({ id }) => id === HEATER)
  expect(heater?.sizes?.['power']?.value).toBe(2)
  expect(heater?.position.x_m).toBeGreaterThan(position?.x_m ?? NaN)
  expect(heater?.position.x_m).toBeLessThan((position?.x_m ?? NaN) + (size?.width_m ?? NaN))
  expect(heater?.position.y_m).toBeGreaterThan(position?.y_m ?? NaN)
  expect(heater?.position.y_m).toBeLessThan((position?.y_m ?? NaN) + (size?.depth_m ?? NaN))
})

test('has a port of its own, and is read there over Modbus', async () => {
  await expect(message()).toContainText(`It answers at 127.0.0.1:${String(HEATER_PORT)}.`)
  await expect(message()).toContainText('The BMS must be told about it.')
  // Its switch, and its setpoint in tenths of a degree.
  expect(await readRegisters(HEATER_PORT, 3, 0, 2)).toEqual([1, 210])
  await panel().getByRole('tab', { name: 'Network' }).click()
  await expect(panel()).toContainText(`Modbus TCP127.0.0.1:${String(HEATER_PORT)}`)
  await expect(panel().getByText('Answers', { exact: true })).toBeVisible()
  await panel().getByRole('tab', { name: 'Live' }).click()
})

test('warms the room at 60x, and glows with its true power', async () => {
  const temperature = async () =>
    Number((await inCore()).points['room-unit-1/room-temperature']?.true_value)
  await expect(inPicture()).toContainText('Electric heater: dark')
  const before = await temperature()
  await slider('Setpoint').fill('26')
  await expect.poll(() => readRegisters(HEATER_PORT, 3, 1, 1)).toEqual([260])
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  await expect(inPicture()).toContainText('Electric heater: glowing at 100 %')
  // In tenths of a kW.
  expect(await readRegisters(HEATER_PORT, 4, 0, 1)).toEqual([20])
  await expect.poll(temperature, { timeout: 60_000 }).toBeGreaterThan(before + 0.5)
})

test('is switched off and made larger', async () => {
  const on = panel().getByRole('switch', { name: 'Switched on' })
  await on.click()
  await expect(inPicture()).toContainText('Electric heater: dark')
  await on.click()
  await expect(inPicture()).toContainText('Electric heater: glowing at 100 %')
  await expect(slider('Size')).toHaveValue('2')
  await slider('Size').fill('3')
  await expect(message()).toContainText('A larger heater warms the room faster')
  await expect.poll(async () => (await heaterInCore())?.sizes?.['power']?.value).toBe(3)
  await page.getByRole('button', { name: 'Undo' }).click()
  await expect(slider('Size')).toHaveValue('2')
})

test('is moved with the keyboard, and back', async () => {
  const before = await heaterInCore()
  await panel().getByRole('button', { name: 'Move', exact: true }).click()
  await expect(hint()).toHaveText(`${CAN_STAND} to move it. Esc cancels.`)
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('ArrowUp')
  await page.keyboard.press('Enter')
  await expect(hint()).toBeHidden()
  await expect(lookAt('Electric heater')).toHaveAttribute('aria-pressed', 'true')
  await expect.poll(async () => (await heaterInCore())?.position).not.toEqual(before?.position)
  await page.getByRole('button', { name: 'Undo' }).click()
  await expect(message()).toHaveText('Undone: Electric heater 1, moved back')
  expect(await heaterInCore()).toEqual(before)
})

test('is walked to a wall with the keyboard, and away from it again', async () => {
  const x = async () => (await heaterInCore())?.position.x_m ?? NaN
  const before = await heaterInCore()
  const walk = async (key: string, times: number) => {
    await panel().getByRole('button', { name: 'Move', exact: true }).click()
    await expect(hint()).toBeVisible()
    for (let i = 0; i < times; i += 1) await page.keyboard.press(key)
    await page.keyboard.press('Enter')
    await expect(lookAt('Electric heater')).toHaveAttribute('aria-pressed', 'true')
  }
  // It stands in the east, which is on the left, because the open side is in the north.
  expect(before?.position.x_m).toBeGreaterThan(6)
  await walk('ArrowRight', 55)
  await expect.poll(x).toBe(0.2)
  await walk('ArrowLeft', 1)
  await expect.poll(x).toBeGreaterThan(0.4)
  await walk('ArrowLeft', 4)
  await expect.poll(x).toBeGreaterThan(1.4)
  // One step for each of the three moves
  for (let i = 0; i < 3; i += 1) await page.getByRole('button', { name: 'Undo' }).click()
  await expect.poll(heaterInCore).toEqual(before)
})

test('is removed, and comes back at the same port when that is undone', async () => {
  await panel().getByRole('button', { name: 'Remove from the building' }).click()
  await expect(message()).toHaveText('Electric heater is removed.')
  await expect(lookAt('Electric heater')).toHaveCount(0)
  await expect(lookAt('Whole building')).toHaveAttribute('aria-pressed', 'true')
  await expect(inPicture()).not.toContainText('Electric heater')

  await page.getByRole('button', { name: 'Undo' }).click()
  await expect(message()).toHaveText('Undone: Electric heater 1, put back')
  await expect(inPicture()).toContainText('Electric heater: glowing at 100 %')
  expect(await readRegisters(HEATER_PORT, 3, 0, 2)).toEqual([1, 260])
})

test('is added to the project of the BMS, and taken out again', async () => {
  const project = join(building, 'bms')
  await lookAt('Electric heater').click()
  const unknown = panel().getByText('The BMS does not know this device')
  await expect(unknown).toBeVisible()
  await panel().getByRole('button', { name: 'Add to the BMS' }).click()
  await expect(message()).toHaveText('The BMS now has Electric heater among its devices.')
  await expect(unknown).toBeHidden()

  const list = await promisify(execFile)(builtProgram(root, 'bsim-bms'), ['list', project])
  const address = `127.0.0.1:${String(HEATER_PORT)}`
  expect(list.stdout).toContain(`${HEATER} (Electric heater, ${address}): online`)

  await page.getByRole('button', { name: 'BMS', exact: true }).click()
  const bms = page.getByRole('region', { name: 'Building management system' })
  await bms.getByRole('tab', { name: 'Devices' }).click()
  await expect(bms.getByRole('row', { name: /Electric heater 1 .*Online/ })).toBeVisible()
  await page.getByRole('button', { name: 'Building', exact: true }).click()

  await lookAt('Electric heater').click()
  await panel().getByRole('button', { name: 'Remove from the building' }).click()
  await expect(message()).toContainText('The BMS still looks for it')
  await message().getByRole('button', { name: 'Take it off the BMS' }).click()
  await expect(message()).toHaveText('The BMS does not look for Electric heater any more.')
  expect(existsSync(join(project, `devices/${HEATER}.json`))).toBe(false)
  // Nothing of this is in the folder of the repository.
  expect(readdirSync(join(original, 'bms/devices'))).toEqual(['ahu-1.json', 'room-unit-1.json'])
})

test('can be taken off the BMS too when placing it was undone', async () => {
  await pick(/^Electric heater/)
  await page.keyboard.press('Enter')
  await message().getByRole('button', { name: 'Add to the BMS' }).click()
  await expect(message()).toHaveText('The BMS now has Electric heater among its devices.')
  const missed = panel().getByRole('region', { name: 'Missed by the BMS' })
  await page.getByRole('button', { name: 'Undo' }).click()
  await expect(message()).toHaveText('Undone: Electric heater 1, taken away again')
  await expect(missed).toContainText('looks for Electric heater 1, which is not in the building.')

  // It is no message, so it is still there later.
  await lookAt('Open office').click()
  await lookAt('Whole building').click()
  await missed.getByRole('button', { name: 'Take it off the BMS' }).click()
  await expect(message()).toHaveText('The BMS does not look for Electric heater 1 any more.')
  await expect(missed).toBeHidden()
  expect(existsSync(join(building, `bms/devices/${HEATER}.json`))).toBe(false)
})

test('has no errors', () => {
  expect(problems).toEqual([])
})

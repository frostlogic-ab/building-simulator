import { createSocket } from 'node:dgram'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { connect } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { AddressList, PointAddress } from '../src/shared/api'
import { launchApp } from './launch'

// One building for all.
test.describe.configure({ mode: 'serial', timeout: 90_000 })

/** Longer than this computer needs to answer itself, in milliseconds. */
const PATIENCE = 5000

let app: ElectronApplication
let page: Page
let folder: string

test.beforeAll(async () => {
  folder = mkdtempSync(join(tmpdir(), 'bsim-protocols-'))
  await start()
})

test.afterAll(async () => {
  await app.close()
  rmSync(folder, { recursive: true, force: true, maxRetries: 5 })
})

async function start(): Promise<void> {
  app = await launchApp()
  page = await app.firstWindow()
  const pause = page.getByRole('button', { name: 'Pause', exact: true })
  // The first start after a build can take a while.
  await expect(pause).toBeEnabled({ timeout: 30_000 })
  // Saves without the window of the system that asks where. Nobody is there to answer it.
  await app.evaluate(({ session }, target) => {
    session.defaultSession.on('will-download', (_, item) => {
      item.setSavePath(`${target}/${item.getFilename()}`)
    })
  }, folder)
  // No value changes between two questions then.
  await pause.click()
  await expect(pause).toHaveAttribute('aria-pressed', 'true')
}

const panel = () => page.getByRole('complementary', { name: 'Details' })
const protocol = (name: string) => panel().getByRole('switch', { name, exact: true })
const points = (name: string) =>
  panel().getByRole('group', { name: 'Addresses for' }).getByRole('button', { name })

/** What the bar at the top shows as long as others can connect. */
const sign = () => page.getByRole('button', { name: 'Open to the network' })

async function openNetwork(equipment: string): Promise<void> {
  await page.locator('.look-at').getByRole('button', { name: equipment, exact: true }).click()
  await panel().getByRole('tab', { name: 'Network' }).click()
}

/** The address list of the device that is shown, as the app exports it. */
async function exported(file: string): Promise<AddressList> {
  const path = join(folder, file)
  rmSync(path, { force: true })
  await panel().getByRole('button', { name: 'This device, JSON', exact: true }).click()
  const read = () => {
    try {
      return readFileSync(path, 'utf8')
    } catch {
      return ''
    }
  }
  await expect.poll(read).toMatch(/\n$/)
  return JSON.parse(read()) as AddressList
}

/** Reads a register, as any Modbus program would. */
function readRegister({ host, port }: AddressList, point: PointAddress): Promise<number> {
  if (!('register' in point)) throw new Error(`${point.point} is not a register`)
  const { table, address, scale } = point
  return new Promise((resolve, reject) => {
    const socket = connect(port, host, () => {
      const request = Buffer.from([0, 1, 0, 0, 0, 6, 0, table === 'input' ? 4 : 3, 0, 0, 0, 1])
      request.writeUInt16BE(address, 8)
      socket.write(request)
    })
    socket.setTimeout(PATIENCE, () => socket.destroy(new Error('no answer over Modbus')))
    socket.on('error', reject)
    socket.on('data', (answer) => {
      socket.destroy()
      resolve(answer.readInt16BE(9) * scale)
    })
  })
}

const OBJECT_TYPES = [
  'analog-input',
  'analog-output',
  'analog-value',
  'binary-input',
  'binary-output',
  'binary-value',
]

/** Reads the present value of an object, as any BACnet program would. */
function readObject(list: AddressList, point: PointAddress): Promise<number> {
  if (!('object_type' in point)) throw new Error(`${point.point} is not an object`)
  const type = { 'multi-state-input': 13, 'multi-state-value': 19 }[point.object_type]
  const object = Buffer.alloc(4)
  const number = type ?? OBJECT_TYPES.indexOf(point.object_type)
  object.writeUInt32BE(number * 2 ** 22 + point.instance)
  const device = Buffer.alloc(4)
  device.writeUInt32BE(list.device_number ?? 0)
  const request = Buffer.from([
    ...[0x81, 0x0a, 0, 0],
    // To the device on network 2, and an answer is expected.
    ...[1, 0x24, 0, 2, 3, ...device.subarray(1), 0xff],
    // ReadProperty of property 85.
    ...[0, 5, 1, 12, 0x0c, ...object, 0x19, 85],
  ])
  request.writeUInt16BE(request.length, 2)
  return new Promise((resolve, reject) => {
    const socket = createSocket('udp4')
    const timer = setTimeout(() => {
      socket.close()
      reject(new Error(`${point.point}: no answer over BACnet`))
    }, PATIENCE)
    socket.on('message', (answer) => {
      clearTimeout(timer)
      socket.close()
      // The value comes after the property that was asked for.
      const opening = answer.indexOf(Buffer.from([0x19, 85, 0x3e]))
      const value = answer.subarray(opening + 3)
      if (opening < 0) reject(new Error(`${point.point}: ${answer.toString('hex')}`))
      else resolve(value[0] === 0x44 ? value.readFloatBE(1) : (value[1] ?? NaN))
    })
    socket.send(request, list.port, list.host)
  })
}

test('turns on BACnet for the air handling unit, which then has the same values on both', async () => {
  await openNetwork('Air handling unit')
  await expect(protocol('Modbus TCP')).toBeChecked()
  await expect(protocol('BACnet/IP')).not.toBeChecked()
  const modbus = await exported('ahu-1.json')
  expect(modbus).toMatchObject({ device: 'ahu-1', protocol: 'modbus-tcp', host: '127.0.0.1' })

  await protocol('BACnet/IP').click()
  await expect(panel()).toContainText(/BACnet\/IPDevice 1001 at 127\.0\.0\.1:\d+/)
  await points('BACnet/IP').click()
  await expect(panel().getByRole('row', { name: /^AI:\d+ Supply air read / })).toBeVisible()
  const bacnet = await exported('ahu-1-bacnet-ip.json')
  expect(bacnet).toMatchObject({ device: 'ahu-1', protocol: 'bacnet-ip', device_number: 1001 })

  // In another order, because each table and each type of object begins anew.
  expect(bacnet.points.map(({ point }) => point).sort()).toEqual(
    modbus.points.map(({ point }) => point).sort(),
  )
  const values = new Map<string, number>()
  for (const point of modbus.points) {
    const object = bacnet.points.find((it) => it.point === point.point)
    if (!object || !('scale' in point)) throw new Error(`${point.point} is not on both`)
    const [register, value] = [await readRegister(modbus, point), await readObject(bacnet, object)]
    // A register has fewer decimals.
    expect(Math.abs(value - register), point.point).toBeLessThan(point.scale / 2 + 1e-4)
    values.set(point.point, value)
  }
  // Something was really read.
  expect(values.get('supply-air-setpoint')).toBeGreaterThan(10)

  // The app shows the same in both tables.
  const setpoint = `${(values.get('supply-air-setpoint') ?? NaN).toFixed(1)} °C`
  const row = (place: string) =>
    panel().getByRole('row', { name: `${place} Supply air setpoint write ${setpoint}` })
  await expect(row('AV:1')).toBeVisible()
  await points('Modbus TCP').click()
  await expect(row('40002')).toBeVisible()
})

test('turns a protocol off and undoes that, as every change', async () => {
  await openNetwork('Air handling unit')
  await protocol('Modbus TCP').click()
  await expect(panel().locator('.address', { hasText: 'Modbus TCP' })).toContainText('Off')
  await expect(page.getByText('The BMS uses that, so it loses contact with it.')).toBeVisible()
  // Nothing is left to choose from.
  await expect(points('BACnet/IP')).toBeHidden()
  await expect(panel().getByRole('row', { name: /^AI:/ }).first()).toBeVisible()
  await page.getByRole('button', { name: 'Undo' }).click()
  await expect(protocol('Modbus TCP')).toBeChecked()

  await page.getByRole('button', { name: 'Close and show the whole building' }).click()
  const activity = panel().getByRole('listitem')
  await expect(activity.filter({ hasText: 'AHU-1 BACnet/IP' })).toContainText('Off → On')
  await expect(activity.filter({ hasText: 'AHU-1 Modbus TCP' }).first()).toContainText('undo')
})

test('turns on OPC UA, which has a node for each point', async () => {
  await openNetwork('Air handling unit')
  await protocol('OPC UA').click()
  await expect(panel()).toContainText(/OPC UA127\.0\.0\.1:\d+/)
  await points('OPC UA').click()
  await expect(panel().getByRole('row', { name: /^s=supply-air Supply air read / })).toBeVisible()
  const list = await exported('ahu-1-opc-ua.json')
  expect(list).toMatchObject({ device: 'ahu-1', protocol: 'opc-ua', host: '127.0.0.1' })
  expect(list.points[0]).toHaveProperty('node_id')
  await protocol('OPC UA').click()
  await expect(panel().locator('.address', { hasText: 'OPC UA' })).toContainText('Off')
})

test('opens the network only after a warning, and shows that everywhere until it ends', async () => {
  const setting = () =>
    panel().getByRole('switch', { name: 'Allow connections from the local network' })
  const question = page.getByRole('dialog', { name: 'Allow connections from the local network?' })

  await openNetwork('Air handling unit')
  await expect(setting()).not.toBeChecked()
  await expect(sign()).toBeHidden()
  await setting().click()
  await expect(question).toContainText('control it')
  await expect(question).toContainText('There is no password')
  // Why the system will ask as well.
  await expect(question).toContainText(
    process.platform === 'darwin'
      ? 'macOS may ask'
      : 'The firewall may ask whether to allow bsim-core',
  )
  // A key that is pressed too early opens nothing.
  await expect(question.getByRole('button', { name: 'Keep it closed' })).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(question).toBeHidden()
  await expect(setting()).not.toBeChecked()

  await setting().click()
  const card = question.getByRole('radio').first()
  await expect(card).toBeChecked()
  // This other address of the computer does as well, and the firewall does not ask a person about
  // it. macOS does not have it, and does not ask.
  if (process.platform !== 'darwin') {
    await card.evaluate((it: { value: string }) => {
      it.value = '127.0.0.2'
    })
  }
  const host = await card.inputValue()
  await question.getByRole('button', { name: 'Allow connections' }).click()
  await expect(question).toBeHidden()
  await expect(setting()).toBeChecked()
  await expect(panel()).toContainText(`Others can connect at ${host}`)
  await expect(panel()).toContainText(`From other computers: ${host}:`)
  await expect(panel()).toContainText(`From other computers: Device 1001 at ${host}:`)

  // The full address is the one to use on the other computer, and so is the one in the file.
  await points('Modbus TCP').click()
  const list = await exported('ahu-1.json')
  expect(list.host).toBe(host)
  const [first] = list.points
  if (!first) throw new Error('The list has no points')
  expect(await readRegister(list, first)).toBeGreaterThan(-60)

  // Wherever the user is.
  await expect(sign()).toBeVisible()
  // It is a warning, so it keeps its words in the narrowest window, where the others have only icons.
  const setWidth = (width: number) =>
    app.evaluate(({ BrowserWindow }, wanted) => {
      BrowserWindow.getAllWindows()[0]?.setSize(wanted, 800)
    }, width)
  await setWidth(860)
  await expect(page.locator('.actions .film-button span')).toBeHidden()
  await expect(sign().getByText('Open to the network')).toBeVisible()
  await setWidth(1280)
  await page.getByRole('button', { name: 'BMS', exact: true }).click()
  await expect(sign()).toBeVisible()
  await sign().click()
  await expect(panel().getByRole('heading', { name: 'Building', exact: true })).toBeVisible()
  await setting().click()
  await expect(setting()).not.toBeChecked()
  await expect(sign()).toBeHidden()
  await expect(readRegister(list, first)).rejects.toThrow()
})

test('is closed again when the building is opened anew', async () => {
  await page.evaluate(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    const answers = []
    const ask = (command) => new Promise((resolve) => {
      answers.push(resolve)
      socket.send(JSON.stringify({ id: 1, command }))
    })
    socket.addEventListener('message', ({ data }) => {
      const message = JSON.parse(data)
      if (message.id === 1) answers.shift()(message)
    })
    await new Promise((resolve) => socket.addEventListener('open', resolve))
    const { interfaces } = await ask({ type: 'list-network-interfaces' })
    const address = ${String(process.platform !== 'darwin')} ? '127.0.0.2' : interfaces[0].address
    await ask({ type: 'open-network', address })
    socket.close()
  })()`)
  await expect(sign()).toBeVisible()

  await app.close()
  await start()
  await openNetwork('Air handling unit')
  await expect(panel()).toContainText('Only programs on this computer can connect.')
  await expect(sign()).toBeHidden()
})

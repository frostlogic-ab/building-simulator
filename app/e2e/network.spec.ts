import { execFile, execFileSync } from 'node:child_process'
import {
  cpSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { promisify } from 'node:util'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { builtProgram } from '../src/main/core-process'
import { bacnetClient } from './bacnet'
import { sendToCore } from './core-commands'
import { launchApp } from './launch'
import { coreOf } from './programs'

// One building for all. The last test ends its core.
test.describe.configure({ mode: 'serial', timeout: 60_000 })

const root = join(import.meta.dirname, '../..')

/**
 * The port of the first device. It is below those that the system gives to anyone who asks, so that
 * no other test gets it.
 */
const PORT = 10_000 + Math.floor(Math.random() * 10_000)
const BACNET_PORT = PORT + 100

let app: ElectronApplication
let page: Page
let folder: string

test.beforeAll(async () => {
  folder = mkdtempSync(join(tmpdir(), 'bsim-network-'))
  app = await launchApp({
    BSIM_MODBUS_PORT: String(PORT),
    BSIM_BACNET_PORT: String(BACNET_PORT),
    // Its own equipment and permissions are here too.
    BSIM_USER_FOLDER: folder,
  })
  page = await app.firstWindow()
  await expect(page.getByRole('button', { name: 'Pause' })).toBeEnabled()
  // Saves without the window of the system that asks where. Nobody is there to answer it.
  await app.evaluate(({ session }, target) => {
    session.defaultSession.on('will-download', (_, item) => {
      item.setSavePath(`${target}/${item.getFilename()}`)
    })
  }, folder)
})

test.afterAll(async () => {
  await app.close()
  rmSync(folder, { recursive: true, force: true, maxRetries: 5 })
})

const panel = () => page.getByRole('complementary', { name: 'Details' })
const bms = () => page.getByRole('region', { name: 'Building management system' })
const register = (name: RegExp) => panel().getByRole('row', { name })

async function openNetwork(equipment: string): Promise<void> {
  await page.locator('.look-at').getByRole('button', { name: equipment, exact: true }).click()
  await panel().getByRole('tab', { name: 'Network' }).click()
}

/** What `bsim-core addresses buildings/one-room` prints, for devices at the ports of this test. */
const printedAddresses = (...options: string[]) =>
  execFileSync(
    builtProgram(root, 'bsim-core'),
    [
      'addresses',
      'buildings/one-room',
      ...['--modbus-port', String(PORT), '--bacnet-port', String(BACNET_PORT)],
      ...options,
    ],
    { cwd: root, encoding: 'utf8' },
  )

/** Presses a button that saves a file, and gives what is in that file. */
async function exported(button: string, file: string): Promise<string> {
  await panel().getByRole('button', { name: button, exact: true }).click()
  const read = () => {
    try {
      return readFileSync(join(folder, file), 'utf8')
    } catch {
      return ''
    }
  }
  await expect.poll(read).toMatch(/\n$/)
  return read()
}

test('shows how to reach a device, and what a program reads there', async () => {
  await openNetwork('Air handling unit')
  await expect(panel()).toContainText(`Modbus TCP127.0.0.1:${String(PORT)}`)
  await expect(panel().getByText('Answers', { exact: true })).toBeVisible()
  await expect(panel()).toContainText('Listens on this computer only.')
  await expect(register(/^30003 Supply air read −?\d+\.\d °C$/)).toBeVisible()
  await expect(register(/^40002 Supply air setpoint write \d+\.\d °C$/)).toBeVisible()

  await openNetwork('Room unit')
  await expect(panel()).toContainText(`Modbus TCP127.0.0.1:${String(PORT + 1)}`)
  await expect(panel()).toContainText(`BACnet/IPDevice 1002 at 127.0.0.1:${String(BACNET_PORT)}`)

  await openNetwork('Heating shut-off valve')
  await expect(panel()).toContainText('It has no points on the network.')
})

test('exports the same address lists as bsim-core addresses', async () => {
  await openNetwork('Room unit')
  expect(await exported('All devices, CSV', 'addresses.csv')).toBe(printedAddresses())
  expect(await exported('All devices, JSON', 'addresses.json')).toBe(
    printedAddresses('--format', 'json'),
  )

  const printed = join(folder, 'printed')
  printedAddresses('--out', printed)
  for (const format of ['csv', 'json']) {
    const file = `room-unit-1.${format}`
    const list = await exported(`This device, ${format.toUpperCase()}`, file)
    expect(list).toBe(readFileSync(join(printed, file), 'utf8'))
  }

  const points = panel().getByRole('group', { name: 'Addresses for' })
  await points.getByRole('button', { name: 'BACnet/IP' }).click()
  for (const format of ['csv', 'json']) {
    const button = `This device, ${format.toUpperCase()}`
    const list = await exported(button, `room-unit-1-bacnet-ip.${format}`)
    const file = join(printed, 'bacnet-ip', `room-unit-1.${format}`)
    expect(list).toBe(readFileSync(file, 'utf8'))
  }
  await points.getByRole('button', { name: 'Modbus TCP' }).click()
})

test('has an example in Python that changes the setpoint', async () => {
  await openNetwork('Room unit')
  await expect(register(/^40001 Setpoint write 21\.0 °C$/)).toBeVisible()

  const text = readFileSync(join(root, 'docs/connect.md'), 'utf8')
  const example = /```python\r?\n(.*?)```/s.exec(text)?.[1] ?? ''
  // As it is written, except that this test cannot have the usual ports.
  const moved = example.replace('5021', String(PORT)).replace('5022', String(PORT + 1))
  const file = join(folder, 'connect.py')
  writeFileSync(file, moved)
  const python = process.platform === 'win32' ? 'python' : 'python3'
  const { stdout } = await promisify(execFile)(python, [file], {
    env: { ...process.env, PYTHONIOENCODING: 'utf-8' },
  })
  expect(stdout).toMatch(/Supply air: +-?\d+\.\d °C\r?\nRoom: +\d+\.\d °C/)
  expect(stdout).toContain('Setpoint is now 22.5 °C')
  await expect(register(/^40001 Setpoint write 22\.5 °C$/)).toBeVisible()
})

test('shows which priority is in force, and who wrote it', async () => {
  const decides = () => panel().getByRole('region', { name: 'Who decides' })
  const row = (name: RegExp) => decides().getByRole('row', { name })
  // The BMS writes over Modbus.
  await openNetwork('Air handling unit')
  await expect(row(/^16 BMS in force (On|Off)$/)).toBeVisible({ timeout: 15_000 })

  // The example in Python has written over Modbus too.
  await openNetwork('Room unit')
  await expect(row(/^16 127\.0\.0\.1:\d+ in force 22\.5 °C$/)).toBeVisible()
  await expect(row(/^Default value 21\.0 °C$/)).toBeVisible()

  const client = await bacnetClient(BACNET_PORT)
  try {
    await client.write(1002, 8, 19)
    await expect(
      decides().getByRole('row', { name: `8 ${client.address} in force 19.0 °C` }),
    ).toBeVisible()
    await expect(row(/^16 127\.0\.0\.1:\d+ 22\.5 °C$/)).toBeVisible()
    await expect(register(/^40001 Setpoint write 19\.0 °C$/)).toBeVisible()

    await client.write(1002, 8, null)
    await expect(row(/^16 127\.0\.0\.1:\d+ in force 22\.5 °C$/)).toBeVisible()
    await expect(row(/^8 /)).toHaveCount(0)
  } finally {
    client.close()
  }
})

test('says who answers for a device: the simulator, or its own program', async () => {
  test.setTimeout(120_000)
  const whoAnswers = () => panel().locator('dl', { hasText: 'Who answers' }).getByRole('definition')
  await openNetwork('Room unit')
  await expect(whoAnswers()).toHaveText('The simulator')

  // The example, at a port that no other test has.
  const NAME = 'smart-heater-modbus'
  const equipment = join(folder, 'equipment', NAME)
  cpSync(join(root, 'examples/python/smart_heater_modbus', NAME), equipment, { recursive: true })
  const port = String(PORT + 1000)
  const python = process.platform === 'win32' ? 'python' : 'python3'
  for (const name of readdirSync(equipment)) {
    const file = join(equipment, name)
    if (statSync(file).isDirectory()) continue
    const text = readFileSync(file, 'utf8').replace('5101', port).replace('"python"', `"${python}"`)
    writeFileSync(file, text)
  }
  await page.getByRole('button', { name: 'Add equipment' }).click()
  const library = page.getByRole('region', { name: 'Add equipment' })
  // The copy, which comes above the examples when the core has found it. Before that, the button of
  // this name is the example, and it moves away under the pointer.
  await library.getByRole('button', { name: 'Smart heater (Modbus) 2 kW', exact: true }).click()
  await expect(page.locator('#placing')).toBeVisible()
  await page.keyboard.press('Enter')

  // Nobody answers before its program runs.
  const question = page.getByRole('dialog', { name: /^Start the program of/ })
  await expect(question).toBeVisible()
  await question.getByRole('button', { name: 'Start program' }).click()
  await openNetwork('Smart heater (Modbus)')
  await expect(whoAnswers()).toHaveText('Its own program')
  await expect(panel()).toContainText(`Modbus TCP127.0.0.1:${port}`)
  const contact = (text: string) => panel().locator('.contact').getByText(text, { exact: true })
  await expect(contact('Answers')).toBeVisible({ timeout: 15_000 })
  await expect(register(/^40001 Setpoint write$/)).toBeVisible()
  await expect(panel()).toContainText('Only the program of the device knows')
  const list = JSON.parse(await exported('This device, JSON', `${NAME}-1.json`)) as object
  expect(list).toMatchObject({ device: `${NAME}-1`, port: Number(port), own_server: true })

  await sendToCore(page, { type: 'stop-program', equipment: `${NAME}-1` })
  await expect(contact('Silent')).toBeVisible({ timeout: 15_000 })
  await openNetwork('Room unit')
  await expect(whoAnswers()).toHaveText('The simulator')
  await expect(contact('Answers')).toBeVisible()
  await expect(register(/^40001 Setpoint write 22\.5 °C$/)).toBeVisible()
})

test('shows the traffic of the BMS, and no answer once the devices are gone', async () => {
  await page.getByRole('button', { name: 'BMS', exact: true }).click()
  await bms().getByRole('tab', { name: 'Traffic' }).click()
  const lines = bms().getByRole('listitem')
  const of = (device: string) => lines.filter({ hasText: device })
  await expect(
    of('AHU-1')
      .filter({ hasText: /FC04 read 30001 to 30019 → −?\d+\.\d °C, .* and 16 more/ })
      .first(),
  ).toBeVisible()
  await expect(
    of('Room unit 1')
      .filter({ hasText: /FC03 read 40001 to 40003 → 22\.5 °C/ })
      .first(),
  ).toBeVisible({ timeout: 15_000 })
  await expect(lines.filter({ hasText: 'no answer' })).toHaveCount(0)

  process.kill(await coreOf(app))
  for (const device of ['AHU-1', 'Room unit 1']) {
    const silent = of(device).filter({ hasText: 'no answer' }).first()
    await expect(silent).toBeVisible({ timeout: 15_000 })
  }

  // They stay when the BMS has stopped too.
  await expect(bms().getByRole('switch', { name: 'BMS running' })).not.toBeChecked({
    timeout: 15_000,
  })
  await expect(lines.first()).toContainText('no answer')
})

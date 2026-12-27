import { spawn, type ChildProcess } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { cp } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { builtProgram } from '../src/main/core-process'
import type { AddressList } from '../src/shared/bms-api'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

const root = join(import.meta.dirname, '../..')
const oneRoom = join(root, 'buildings/one-room')
/** The device in the project of the BMS that belongs to somebody else. */
const VISITOR = 'chiller-9'

let folder: string
/** A copy, because the test changes the building and the project of the BMS. */
let building: string
/** Another simulator, with a certificate that nobody has seen. Its unit plays the chiller. */
let stranger: ChildProcess
let strangerPort: number
/** Where the unit of the building that is open listens. */
let unitAddress: string
let app: ElectronApplication
let page: Page
const problems: string[] = []

const copy = (to: string) =>
  cp(oneRoom, to, { recursive: true, filter: (path) => !path.endsWith('data') })

const devicesOf = (project: string) => join(project, 'bms/devices')

function speakOpcUa(project: string, device: string): void {
  const file = join(project, 'equipment.json')
  const content = JSON.parse(readFileSync(file, 'utf8')) as {
    equipment: { id: string; protocols?: string[] }[]
  }
  for (const it of content.equipment) if (it.id === device) it.protocols = ['modbus-tcp', 'opc-ua']
  writeFileSync(file, JSON.stringify(content))
}

/** Starts the other simulator, and gives the port of its unit. */
async function startStranger(project: string): Promise<number> {
  const ports = ['modbus', 'bacnet', 'opcua', 'link'].flatMap((it) => [`--${it}-port`, '0'])
  stranger = spawn(builtProgram(root, 'bsim-core'), ['serve', project, ...ports], {
    stdio: ['pipe', 'pipe', 'inherit'],
    env: { ...process.env, BSIM_USER_FOLDER: join(folder, 'stranger-user') },
  })
  stranger.stdin?.write('a-key-for-tests-with-40-characters-in-it\n')
  if (!stranger.stdout) throw new Error('It says nothing')
  for await (const line of createInterface(stranger.stdout)) {
    const port = /^ahu-1 opc-ua 127\.0\.0\.1:(\d+)$/.exec(line)?.[1]
    if (port) return Number(port)
  }
  throw new Error('It ended before it said where its unit is')
}

test.beforeAll(async () => {
  // Two buildings start, and each makes a certificate first.
  test.setTimeout(90_000)
  folder = mkdtempSync(join(tmpdir(), 'bsim-opcua-'))
  const other = join(folder, 'stranger')
  building = join(folder, 'one-room')
  await Promise.all([copy(other), copy(building)])
  speakOpcUa(other, 'ahu-1')
  speakOpcUa(building, 'ahu-1')
  strangerPort = await startStranger(other)

  const point = { access: 'read', kind: 'number', unit: '°C', min: -40, max: 80 }
  const list = {
    device: VISITOR,
    name: 'Chiller of the neighbour',
    protocol: 'opc-ua',
    host: '127.0.0.1',
    port: strangerPort,
    points: [{ point: 'supply-air', ...point, node_id: 'ns=2;s=supply-air', data_type: 'Double' }],
  }
  mkdirSync(devicesOf(building), { recursive: true })
  writeFileSync(join(devicesOf(building), `${VISITOR}.json`), JSON.stringify(list))

  app = await launchApp({ BSIM_BUILDING: building, BSIM_USER_FOLDER: join(folder, 'user') })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  unitAddress = await addressOfUnit()
  // It has an alarm by now: the chiller is silent.
  await page.getByRole('button', { name: /^BMS/ }).click()
  await open('Devices')
})

test.afterAll(async () => {
  await app.close()
  // It ends by itself then.
  const ended = new Promise((resolve) => stranger.once('exit', resolve))
  stranger.stdin?.end()
  await ended
  rmSync(folder, { recursive: true, force: true, maxRetries: 5 })
})

const bms = () => page.getByRole('region', { name: 'Building management system' })
const open = (name: string) => bms().getByRole('tab', { name }).click()
const row = (name: RegExp) => bms().getByRole('row', { name })
const found = () => bms().getByRole('form', { name: 'Devices that were found' })
const question = () => bms().getByRole('region', { name: 'Certificate of the device' })
const line = (text: RegExp) => bms().getByRole('listitem').filter({ hasText: text }).first()

async function browse(address: string): Promise<void> {
  await bms().getByRole('textbox', { name: 'Address of the OPC UA server' }).fill(address)
  await bms().getByRole('button', { name: 'Browse' }).click()
}

/** As the app shows it when the user looks at the building. */
async function addressOfUnit(): Promise<string> {
  await page.locator('.look-at').getByRole('button', { name: 'Air handling unit' }).click()
  const panel = page.getByRole('complementary', { name: 'Details' })
  await panel.getByRole('tab', { name: 'Network' }).click()
  const address = panel.locator('.address', { hasText: 'OPC UA' }).locator('code').first()
  await expect(address).toHaveText(/^127\.0\.0\.1:\d+$/)
  return (await address.textContent()) ?? ''
}

test('changes a device to OPC UA, and nobody is asked about its certificate', async () => {
  await expect(row(/^AHU-1.* Modbus TCP 127\.0\.0\.1:\d+ .*Online/)).toBeVisible()
  await browse(unitAddress)
  const unit = found().getByRole('checkbox', { name: /^Air handling unit The BMS reads it over/ })
  await expect(unit).not.toBeChecked()
  await unit.check()
  await found().getByRole('button', { name: 'Add to the BMS' }).click()
  await expect(row(/^AHU-1.* OPC UA 127\.0\.0\.1:\d+ .*Online/)).toBeVisible()

  const file = join(devicesOf(building), 'ahu-1.json')
  const list = JSON.parse(readFileSync(file, 'utf8')) as AddressList
  const before = JSON.parse(readFileSync(join(devicesOf(oneRoom), 'ahu-1.json'), 'utf8')) as {
    points: { point: string }[]
  }
  expect(list).toMatchObject({ device: 'ahu-1', protocol: 'opc-ua' })
  const names = (points: { point: string }[]) => points.map(({ point }) => point).sort()
  expect(names(list.points)).toEqual(names(before.points))
})

test('shows in the traffic what goes over OPC UA', async () => {
  await open('Traffic')
  await expect(line(/AHU-1 ?Read ns=2;s=\S+ → /)).toBeVisible({ timeout: 30_000 })
  await expect(line(/Read ns=2/).locator('.protocol-dot')).toHaveClass(/opc-ua/)
  await open('Devices')
})

test('asks once whether the certificate of a stranger is right', async () => {
  const chiller = row(/^Chiller 9/)
  await expect(chiller).toContainText('nobody has said yet that its certificate is right')
  await expect(question()).toHaveCount(1)
  await expect(question()).toContainText(/SHA-256([0-9a-f]{4} ?){16}/)

  await browse(`opc.tcp://127.0.0.1:${String(strangerPort)}`)
  await expect(bms().getByRole('status')).toHaveText('The BMS does not know this server yet.')
  const trust = question().getByRole('button', { name: 'Trust this certificate' })
  await expect(trust).toHaveCount(2)
  await trust.last().click()

  // It goes on by itself, and the device in the list is read too.
  await expect(bms().getByRole('status')).toHaveText('No new device.')
  await expect(found()).toContainText('In the BMS already')
  await expect(row(/^Chiller 9.* OPC UA .*\d+\.\d °C Online/)).toBeVisible()
  await expect(question()).toHaveCount(0)
})

test('has no errors', () => {
  expect(problems).toEqual([])
})

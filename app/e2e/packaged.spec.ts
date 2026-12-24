import { execFileSync } from 'node:child_process'
import {
  cpSync,
  existsSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { _electron, expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { packedProgram } from '../src/main/core-process'

// `npm run package` makes the package. CI installs it, and says where in BSIM_INSTALLED_APP.
const onMac = process.platform === 'darwin'
const installed = process.env['BSIM_INSTALLED_APP']
const packed =
  installed ??
  join(import.meta.dirname, '../dist', onMac ? 'mac-arm64/Building Simulator.app' : 'win-unpacked')

test.describe.configure({ mode: 'serial', timeout: 60_000 })
test.skip(
  !installed && !existsSync(packed),
  'There is no package. Make one with `npm run package`.',
)

let folder: string
/** The packaged app, away from the source folder. */
let copy: string
let resources: string
let ownBuilding: string
let app: ElectronApplication
let page: Page

test.beforeAll(async () => {
  test.setTimeout(120_000)
  // The system tells the full names of processes, and the usual name of this folder can be short.
  folder = realpathSync.native(mkdtempSync(join(tmpdir(), 'building-simulator-')))
  copy = join(folder, onMac ? 'Building Simulator.app' : 'app')
  // A changed link would break the signature on macOS.
  cpSync(packed, copy, { recursive: true, verbatimSymlinks: true })
  resources = join(copy, onMac ? 'Contents/Resources' : 'resources')
  ownBuilding = join(folder, 'user/buildings/one-room')
  await start()
})

test.afterAll(async () => {
  await app.close()
  rmSync(folder, { recursive: true, force: true, maxRetries: 10 })
})

async function start(): Promise<void> {
  const env = { ...process.env } as Record<string, string>
  delete env['ELECTRON_RUN_AS_NODE']
  // A packaged app must not listen to this one.
  env['ELECTRON_RENDERER_URL'] = 'http://127.0.0.1:9/'
  app = await _electron.launch({
    executablePath: join(
      copy,
      onMac ? 'Contents/MacOS/Building Simulator' : 'Building Simulator.exe',
    ),
    args: [`--user-data-dir=${join(folder, 'user')}`],
    cwd: folder,
    env: { ...env, BSIM_MODBUS_PORT: '0', BSIM_BACNET_PORT: '0' },
  })
  page = await app.firstWindow()
}

async function expectRunningBuilding(): Promise<void> {
  const time = page.getByRole('time')
  await expect(time).toHaveText(/\d\d:\d\d/, { timeout: 30_000 })
  const before = await time.innerText()
  await expect(time).not.toHaveText(before)
}

/** The full names of the programs that run from the copy. */
function runningPrograms(): string[] {
  const output = onMac
    ? execFileSync('ps', ['-axww', '-o', 'comm='], { encoding: 'utf8' })
    : execFileSync(
        'powershell.exe',
        ['-NoProfile', '-Command', '(Get-CimInstance Win32_Process).ExecutablePath'],
        { encoding: 'utf8' },
      )
  return output
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((path) => path.startsWith(folder))
}

test('runs the building with the packed core and BMS, in the folder of the user', async () => {
  await expectRunningBuilding()
  expect(await app.evaluate((electron) => electron.app.isPackaged)).toBe(true)
  await expect
    .poll(runningPrograms, { timeout: 30_000 })
    .toEqual(
      expect.arrayContaining([
        packedProgram(resources, 'bsim-core'),
        packedProgram(resources, 'bsim-bms'),
      ]),
    )
  expect(existsSync(join(ownBuilding, 'building.json'))).toBe(true)
})

test('has the equipment, the examples and the licence texts with it', () => {
  expect(existsSync(join(resources, 'equipment/ahu/equipment.json'))).toBe(true)
  for (const example of ['python', 'c']) {
    const file = `smart_heater/smart-heater-${example}/equipment.json`
    expect(existsSync(join(resources, 'examples', example, file))).toBe(true)
  }
  expect(readFileSync(join(resources, 'licences/LICENSE.txt'), 'utf8')).toContain('PolyForm')
})

test('opens the third-party licences', async () => {
  const open = async (id: string) => {
    const opened = app.waitForEvent('window')
    await app.evaluate(({ Menu }, item) => {
      Menu.getApplicationMenu()?.getMenuItemById(item)?.click()
    }, id)
    return opened
  }
  const list = await open('licences-third-party')
  await expect(list.getByRole('heading', { name: 'Third-party licences' })).toBeVisible()
  // One from npm, and one from each of the Rust programs.
  for (const name of ['electron', 'tokio-modbus', 'rusqlite']) {
    await expect(
      list.locator('summary').filter({ hasText: new RegExp(`^${name} \\d`) }),
    ).toHaveCount(1)
  }
  await list
    .locator('summary')
    .filter({ hasText: /^rusqlite \d/ })
    .click()
  await expect(
    list.getByText('Permission is hereby granted').filter({ visible: true }),
  ).toBeVisible()
  await list.close()

  for (const id of ['licences-chromium', 'licences-rust-standard-library']) {
    const other = await open(id)
    await expect(other.getByText('Copyright').first()).toBeAttached()
    await other.close()
  }
})

test('leaves no program behind, and keeps what the user has changed', async () => {
  await app.close()
  await expect.poll(runningPrograms).toEqual([])

  const file = join(ownBuilding, 'building.json')
  const changed = readFileSync(file, 'utf8').replace('"One room"', '"My room"')
  writeFileSync(file, changed)
  await start()
  await expect(page.getByText('My room', { exact: true })).toBeVisible()
  await expectRunningBuilding()
  await app.close()
  await expect.poll(runningPrograms).toEqual([])

  expect(readFileSync(file, 'utf8')).toBe(changed)
  const packedFile = join(resources, 'buildings/one-room/building.json')
  expect(readFileSync(packedFile, 'utf8')).toContain('"One room"')
})

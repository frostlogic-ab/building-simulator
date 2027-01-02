import { existsSync, mkdtempSync, readdirSync, rmSync } from 'node:fs'
import { connect } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import {
  _electron,
  expect as usual,
  test,
  type ElectronApplication,
  type Page,
} from '@playwright/test'
import { goToTime } from './core-clock'
import { readFromCore, sendToCore } from './core-commands'

// Section 3 of the spec in the packaged app, with the office: what someone can do with it, in the order
// of the spec. docs/office.md has the same list. `node scripts/office.mjs package` makes the package and
// runs this.
const onMac = process.platform === 'darwin'
const packed =
  process.env['BSIM_INSTALLED_APP'] ??
  join(import.meta.dirname, '../dist', onMac ? 'mac-arm64/Building Simulator.app' : 'win-unpacked')

// One building for all. Each test goes on where the one before it has stopped.
test.describe.configure({ mode: 'serial', timeout: 400_000 })
test.skip(!existsSync(packed), 'There is no package. Make one with `npm run package`.')
// A whole office takes its time to open on a computer that has more to do.
const expect = usual.configure({ timeout: 90_000 })

const OFFICE = 'My office, Stockholm'

let folder: string
let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  folder = mkdtempSync(join(tmpdir(), 'bsim-packaged-office-'))
  const env = { ...process.env } as Record<string, string>
  delete env['ELECTRON_RENDERER_URL']
  delete env['ELECTRON_RUN_AS_NODE']
  app = await _electron.launch({
    executablePath: join(
      packed,
      onMac ? 'Contents/MacOS/Building Simulator' : 'Building Simulator.exe',
    ),
    args: [`--user-data-dir=${join(folder, 'user-data')}`],
    env: {
      ...env,
      BSIM_MODBUS_PORT: '0',
      BSIM_BACNET_PORT: '0',
      BSIM_OPCUA_PORT: '0',
      BSIM_BUILDINGS_FOLDER: join(folder, 'buildings'),
      BSIM_USER_FOLDER: join(folder, 'user'),
    },
  })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
})

test.afterAll(async () => {
  // The app asks what to do with changes that are not saved, and nobody is there to answer.
  await app.evaluate(({ dialog }) => {
    dialog.showMessageBox = () => Promise.resolve({ response: 1, checkboxChecked: false })
  })
  await app.close()
  rmSync(folder, { recursive: true, force: true, maxRetries: 10 })
})

const button = (name: string) => page.getByRole('button', { name, exact: true })
const panel = () => page.getByRole('complementary', { name: 'Details' })
const flows = () => page.locator('#flows-in-3d')
const equipment = () => page.locator('#equipment-in-3d')
const lookAt = (name: string) =>
  page.locator('.look-at').getByRole('button', { name, exact: true }).click()
const picture = (name: string) => page.screenshot({ path: test.info().outputPath(`${name}.png`) })
const number = async (point: `${string}/${string}`) =>
  Number((await readFromCore(page, point))?.true_value)
const isOn = async (point: `${string}/${string}`) => (await readFromCore(page, point))?.true_value

/** Chooses an item of the File menu, which must be one that can be chosen now. */
async function choose(item: string): Promise<void> {
  const isEnabled = () =>
    app.evaluate(({ Menu }, id) => Menu.getApplicationMenu()?.getMenuItemById(id)?.enabled, item)
  await expect.poll(isEnabled).toBe(true)
  await app.evaluate(({ Menu }, id) => {
    ;(Menu.getApplicationMenu()?.getMenuItemById(id)?.click as () => void)()
  }, item)
}

/** The simulated time that the app shows, in seconds. */
const shownTime = async () =>
  Date.parse(`${(await page.locator('.clock time').getAttribute('datetime')) ?? ''}Z`) / 1000

test('Start: a copy of the office with other options, which runs at once', async () => {
  await page.locator('.card').filter({ hasText: 'Office' }).first().click()
  await page.getByRole('textbox', { name: 'Name' }).fill('My office')
  await page.getByRole('combobox', { name: 'Insulation' }).selectOption('better')
  await page.getByRole('spinbutton', { name: 'Number of people' }).fill('40')
  await picture('start')
  await page.getByRole('button', { name: 'Start building' }).click()
  await expect(page.locator('header').getByRole('button', { name: OFFICE })).toBeVisible()
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  const before = await shownTime()
  await expect.poll(shownTime).toBeGreaterThan(before)
  expect(readdirSync(join(folder, 'buildings'))).toEqual(['My office'])
})

test('Start: the changed building becomes a template of its own', async () => {
  await choose('save-as-template')
  const question = page.getByRole('dialog', { name: 'Save this building as a template' })
  await question.getByRole('textbox', { name: 'Name' }).fill('Warm office')
  await page.keyboard.press('Enter')
  await expect(question).toBeHidden()
  expect(readdirSync(join(folder, 'user/templates'))).toEqual(['warm-office'])
})

test('1: the building is cut open floor by floor', async () => {
  await goToTime(page, '2026-01-19T10:00')
  const floors = page.getByRole('group', { name: 'Show floors up to' })
  const tags = page.locator('#room-labels button')
  await expect(tags).toHaveCount(17)
  for (const [name, rooms] of [
    ['Floor 3', 16],
    ['Floor 2', 13],
    ['Floor 1', 9],
    ['Basement', 4],
    ['Roof', 17],
  ] as const) {
    await floors.getByRole('button', { name, exact: true }).click()
    await expect(tags).toHaveCount(rooms)
  }
})

test('2: each system lights up through the building', async () => {
  await button('1×').click()
  for (const [system, moves] of [
    ['air', /duct: air at .*, moving/],
    ['heat', /pipe: water at .*, moving/],
    ['cool', /moving/],
    ['el', /cable: pulses/],
    ['water', /taps 1 kitchen cold: water at .*, moving/],
  ] as const) {
    // Tap water only moves when someone uses it.
    if (system === 'water') {
      await lookAt('Kitchen and toilets, open office')
      await panel().getByRole('switch', { name: 'Kitchen' }).click()
      await expect.poll(() => isOn('taps-1/kitchen')).toBe(true)
    }
    await page.locator(`.system-${system}`).click()
    await expect(page.locator(`.system-${system}`)).toHaveAttribute('aria-pressed', 'true')
    await expect(flows()).toContainText(moves)
    await picture(`system-${system}`)
  }
})

test('3: a machine opens, and shows how it works with live values and its history', async () => {
  await lookAt('Chiller')
  await expect(panel().getByRole('heading', { name: 'Chiller' }).first()).toBeVisible()
  await expect(panel()).toContainText('Refrigeration is the least accurate part')
  // The corners of the cycle, with the pressures and temperatures of now.
  await expect(panel().getByRole('row', { name: /^1 ?Before the compressor/ })).toHaveText(
    /\d bar.*\d °C$/,
  )
  const history = panel().getByRole('img', { name: 'Chiller: cold water out, last 24 hours' })
  await history.scrollIntoViewIfNeeded()
  await picture('chiller')
  // The arrow keys read a value of some time ago out of it.
  await history.focus()
  for (let i = 0; i < 5; i++) await page.keyboard.press('ArrowLeft')
  await expect(panel().locator('.chart .tip').filter({ hasText: /\d/ }).first()).toContainText(
    /\d\d:\d\d.*\d °C/,
  )
})

test('4: with the heating off, the rooms cool', async () => {
  await lookAt('Whole building')
  await goToTime(page, '2026-01-19T20:00')
  const before = await number('room-unit-1/room-temperature')
  await lookAt('Heating supply valve, floor 2')
  const valve = panel().getByRole('switch', { name: 'Valve open' })
  await valve.click()
  await expect(valve).not.toBeChecked()
  await expect(equipment()).toContainText('Heating supply valve, floor 2: valve closed')
  await button('600×').click()
  await expect
    .poll(() => number('room-unit-1/room-temperature'), { timeout: 240_000 })
    .toBeLessThan(before - 0.5)
  await button('Pause').click()
  await picture('heating-off')
})

test('5: a larger fan changes the building while it runs', async () => {
  await lookAt('Air handling unit')
  const fan = panel().getByRole('slider', { name: 'Fan size', exact: true })
  const before = Number(await fan.inputValue())
  await fan.focus()
  await page.keyboard.press('ArrowRight')
  await expect.poll(async () => Number(await fan.inputValue())).toBeGreaterThan(before)
  await expect(button('Undo')).toBeEnabled()
  await expect(page.getByText('Not saved', { exact: true })).toBeVisible()
})

test('6: a heater from the library warms the room', async () => {
  await lookAt('Meeting room')
  await button('Add equipment').click()
  await page
    .getByRole('region', { name: 'Add equipment' })
    .getByRole('button', { name: /^Electric heater/ })
    .click()
  await page.keyboard.press('Enter')
  await expect(panel().getByRole('heading', { name: 'Electric heater' })).toBeVisible()
  await expect(equipment()).toContainText('Electric heater')
  const before = await number('electric-heater-1/room-temperature')
  await panel().getByRole('slider', { name: 'Setpoint', exact: true }).fill('28')
  await button('60×').click()
  await expect.poll(() => number('electric-heater-1/power')).toBeGreaterThan(1.9)
  await expect
    .poll(() => number('electric-heater-1/room-temperature'), { timeout: 60_000 })
    .toBeGreaterThan(before + 0.5)
  await button('Pause').click()
  await picture('added')
})

test('7: a change is undone, and the building is saved with a moment to go back to', async () => {
  // First its setpoint, and then the heater itself.
  await button('Undo').click()
  await expect(panel().getByRole('slider', { name: 'Setpoint', exact: true })).toHaveValue('21')
  await expect(equipment()).toContainText('Electric heater')
  await button('Undo').click()
  await expect(page.locator('.message')).toContainText('Undone')
  await expect(equipment()).not.toContainText('Electric heater')
  await choose('save')
  await expect(page.getByText('Not saved', { exact: true })).toBeHidden()

  const file = join(folder, 'evening.json')
  await app.evaluate(({ dialog }, path) => {
    dialog.showSaveDialog = () => Promise.resolve({ canceled: false, filePath: path })
    dialog.showOpenDialog = () => Promise.resolve({ canceled: false, filePaths: [path] })
  }, file)
  await choose('save-moment')
  await expect.poll(() => existsSync(file)).toBe(true)
  const saved = await shownTime()
  await button('600×').click()
  await expect.poll(shownTime).toBeGreaterThan(saved + 1800)
  await choose('open-moment')
  await expect.poll(shownTime).toBeLessThan(saved + 600)
})

test('8: the weather, the people and the time of day are set by hand', async () => {
  await lookAt('Whole building')
  const outdoors = panel().getByRole('slider', { name: 'Outdoor temperature' })
  await outdoors.focus()
  await page.keyboard.press('Home')
  // The weather takes ten minutes to change, and the app offers to go faster.
  await button('Watch at 60×').click()
  await expect.poll(() => number('outdoor/temperature')).toBe(-25)
  await lookAt('Meeting room')
  await panel().getByRole('slider', { name: 'People', exact: true }).fill('7')
  await expect.poll(() => number('meeting-room/people')).toBe(7)
  const hour = new Date((Math.ceil((await shownTime()) / 3600) + 1) * 3_600_000)
  await goToTime(page, hour.toISOString().slice(0, 16))
  await expect.poll(shownTime).toBeGreaterThanOrEqual(hour.getTime() / 1000)
})

test('9: the BMS has its overview, schedule, setpoints, alarms and trends', async () => {
  await button('1×').click()
  await page.getByRole('button', { name: /^BMS/ }).click()
  const bms = page.getByRole('region', { name: 'Building management system' })
  await expect(bms.locator('.room-tiles li').first()).toBeVisible()
  // By place, because the name of the alarms has their number in it.
  const tabs = bms.getByRole('tab')
  const names = (await tabs.allTextContents()).map((name) => name.replace(/\W*\d*$/, ''))
  for (const [i, name] of names.entries()) {
    await tabs.nth(i).click()
    await expect(tabs.nth(i)).toHaveAttribute('aria-selected', 'true')
    await picture(`bms-${name.toLowerCase().replaceAll(/\W+/g, '-')}`)
  }
  expect(names).toEqual(expect.arrayContaining(['Overview', 'Schedule', 'Alarms', 'Trends']))

  // It asks the rooms for more heat, over the network.
  await tabs.first().click()
  const before = await number('room-unit-1/setpoint')
  await bms.getByRole('slider', { name: 'Move every room setpoint' }).fill('1.5')
  await expect.poll(() => number('room-unit-1/setpoint')).toBe(before + 1.5)
  await page.getByRole('button', { name: 'Building', exact: true }).click()
})

test('10: time stands still, follows the clock, and goes faster', async () => {
  await button('Pause').click()
  const before = await shownTime()
  await page.waitForTimeout(1500)
  expect(await shownTime()).toBe(before)
  await button('60×').click()
  await expect.poll(shownTime).toBeGreaterThan(before + 120)
})

test('11: software of your own runs as equipment, and is on the network', async () => {
  await lookAt('Meeting room')
  await button('Add equipment').click()
  const name = 'Smart heater (Python)'
  await page
    .getByRole('region', { name: 'Add equipment' })
    .getByRole('group', { name: 'Your own software' })
    .getByRole('button', { name })
    .click()
  await expect(page.locator('#placing')).toBeVisible()
  await page.keyboard.press('Enter')
  const question = page.getByRole('dialog', { name: `Start the program of ${name}?` })
  await question.getByRole('button', { name: 'Start program' }).click()
  await panel().getByRole('tab', { name: 'Program' }).click()
  await expect(panel().locator('.program-file').getByRole('status')).toHaveText('Runs in step')
  await picture('own-software')
  await panel().getByRole('tab', { name: 'Network' }).click()
  await expect(panel().getByText('Answers', { exact: true })).toBeVisible()
  // The BMS can use it, as any other device.
  await panel().getByRole('tab', { name: 'Live' }).click()
  await panel().getByRole('button', { name: 'Add to the BMS' }).click()
  await expect(page.locator('.message')).toHaveText(`The BMS now has ${name} among its devices.`)
})

test('12: another program reads a device over its protocol', async () => {
  await lookAt('Air handling unit')
  await panel().getByRole('tab', { name: 'Network' }).click()
  const address = panel().locator('.address', { hasText: 'Modbus TCP' }).locator('code').first()
  await expect(address).toHaveText(/^127\.0\.0\.1:\d+$/)
  const port = Number((await address.innerText()).split(':')[1])
  // This test is another program. It asks unit 1 for input register 30001, the first that it has.
  const answer = await new Promise<Buffer>((done, fail) => {
    const socket = connect(port, '127.0.0.1', () => {
      socket.write(Buffer.from([0, 1, 0, 0, 0, 6, 1, 4, 0, 0, 0, 1]))
    })
    socket.on('error', fail)
    socket.once('data', (data) => {
      socket.destroy()
      done(data)
    })
  })
  // The same function, without the bit of an error, and two bytes.
  expect([...answer.subarray(7, 9)]).toEqual([4, 2])
})

test('13: a recorded run is filmed with the shots of the building', async () => {
  await lookAt('Whole building')
  await button('Record').click()
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  await expect(button('Stop recording')).toContainText('0:0', { timeout: 30_000 })
  await page.waitForTimeout(3000)
  await button('Stop recording').click()
  await button('Recordings').click()
  await page
    .getByRole('region', { name: 'Recordings' })
    .getByRole('button', { name: /^Play / })
    .first()
    .click()
  await expect(page.locator('.replay-banner')).toBeVisible()
  await button('Film view').click()
  await expect(page.locator('#film')).toHaveAttribute('data-state', 'playing')
  for (const part of ['#top', '#left', '#right']) await expect(page.locator(part)).toBeHidden()
  await page.keyboard.press('x')
  const exporter = page.getByRole('region', { name: 'Export video' })
  await expect(exporter.getByLabel('Size')).toContainText('4K (3840 × 2160)')
  await picture('film')
})

test('nothing went wrong in the page', () => {
  expect(problems).toEqual([])
})

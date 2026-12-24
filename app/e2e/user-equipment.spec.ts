import { execFile } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { promisify } from 'node:util'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { builtProgram } from '../src/main/core-process'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped. Drawing takes a while
// on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

const root = join(import.meta.dirname, '../..')
const HEATER = 'smart-heater-1'
const BATTERY = 'heat-battery-1'

let app: ElectronApplication
let page: Page
/** The user's own folder, in place of the one of the person who runs this. */
let user: string
/** The equipment.json that the command has made. */
let file: string
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  user = mkdtempSync(join(tmpdir(), 'bsim-own-'))
  app = await launchApp({ BSIM_USER_FOLDER: user })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  await app.close()
  rmSync(user, { recursive: true, force: true, maxRetries: 10 })
})

const addButton = () => page.getByRole('button', { name: 'Add equipment' })
const library = () => page.getByRole('region', { name: 'Add equipment' })
/** Those that are the user's, and not an example that they can choose. */
const own = () =>
  library()
    .getByRole('group', { name: 'Your own software' })
    .getByRole('button')
    .filter({ hasNotText: 'Example, ' })
const mistakes = () => page.locator('.equipment-problems')
const inPicture = () => page.locator('#equipment-in-3d')
const lookAt = (name: string) => page.locator('.look-at').getByRole('button', { name, exact: true })
const panel = () => page.getByRole('complementary', { name: 'Details' })

/** Puts it in the middle of the room, with the keyboard. */
async function place(name: RegExp): Promise<void> {
  await addButton().click()
  await own().filter({ hasText: name }).click()
  await expect(page.locator('#placing')).toBeVisible()
  await page.keyboard.press('Enter')
  await expect(page.locator('#placing')).toBeHidden()
}

const trueNumber = async (point: string) => Number((await readFromCore(page, point))?.true_value)

test('a folder made by the command is in the library at once, without a restart', async () => {
  await addButton().click()
  await expect(library().getByRole('button', { name: /^Electric heater/ })).toBeVisible()
  await expect(own()).toHaveCount(0)

  const options = { env: { ...process.env, BSIM_USER_FOLDER: user } }
  const command = ['new-equipment', 'Smart heater']
  const { stdout } = await promisify(execFile)(builtProgram(root, 'bsim-core'), command, options)
  const [folder = ''] = stdout.split(/\r?\n/)
  expect(folder).toBe(join(user, 'equipment', 'smart-heater'))
  file = join(folder, 'equipment.json')

  await expect(own()).toHaveText([/^Smart heater 2 kW, thermostat$/])
  await expect(mistakes()).toBeEmpty()
  await page.keyboard.press('Escape')
})

test('it can be placed without a change, and it works', async () => {
  await place(/^Smart heater/)
  await expect(lookAt('Smart heater')).toHaveAttribute('aria-pressed', 'true')
  await expect(panel().getByRole('heading', { name: 'Smart heater' })).toBeVisible()
  await expect(page.locator('.message')).toContainText('Smart heater stands in the')
  // It is drawn from the 3D parts that its file names, with the lamp of its controller.
  await expect(inPicture()).toContainText('Smart heater: ')

  // It is a real thermostat, so it heats when the room is colder than what is asked.
  await sendToCore(page, {
    type: 'change-setting',
    equipment: HEATER,
    setting: 'setpoint',
    value: 30,
  })
  await expect.poll(() => trueNumber(`${HEATER}/power`)).toBe(2)
})

test('a mistake is shown with file, field and advice, and is gone when it is corrected', async () => {
  const good = readFileSync(file, 'utf8')
  const write = (from: string, to: string) => {
    expect(good).toContain(from)
    writeFileSync(file, good.replace(from, to))
  }

  write('"part": "element" } }', '"part": "elemnt" } }')
  await expect(mistakes().getByRole('heading')).toHaveText('Your own equipment has a mistake')
  const [mistake] = [mistakes().getByRole('listitem')]
  await expect(mistake.locator('b')).toHaveText('smart-heater/equipment.json')
  await expect(mistake.locator('code')).toHaveText('sensors[0].measures.power.part')
  await expect(mistake).toContainText('there is no part with the id "elemnt"')
  await expect(mistake).toContainText('Use one of these: element')
  // The heater in the building goes on as it was.
  expect(await trueNumber(`${HEATER}/power`)).toBe(2)

  // Another one takes its place.
  write('"type": "electric-heater"', '"type": "electric-heatr"')
  await expect(mistake.locator('code')).toHaveText('body[0].type')
  await expect(mistake).toContainText('expected one of `fan`')

  // Half a file has a place in it, but no field.
  writeFileSync(file, good.slice(0, 200))
  await expect(mistake.locator('code')).toHaveCount(0)
  await expect(mistake).toContainText('this is not JSON: EOF')
  await expect(mistake).toContainText('Look for a comma')

  writeFileSync(file, good)
  await expect(mistakes()).toBeEmpty()
  await expect(mistakes()).toBeHidden()
  expect(await trueNumber(`${HEATER}/power`)).toBe(2)
})

test('a change of the file changes the equipment in the building and in the library', async () => {
  const good = readFileSync(file, 'utf8')
  writeFileSync(
    file,
    good
      .replace('"name": "Smart heater"', '"name": "Clever heater"')
      .replace('"id": "room-temperature",', '"id": "air-in-the-room",')
      .replace(
        '{ "sensor": { "id": "room-temperature" } }',
        '{ "sensor": { "id": "air-in-the-room" } }',
      )
      .replace('"measured": "room-temperature"', '"measured": "air-in-the-room"'),
  )
  await expect.poll(() => trueNumber(`${HEATER}/air-in-the-room`)).toBeGreaterThan(10)
  await expect(mistakes()).toBeEmpty()
  await addButton().click()
  await expect(own()).toHaveText([/^Clever heater/])
  await page.keyboard.press('Escape')
})

test('the example in the guide runs with its own program', async () => {
  const guide = readFileSync(join(root, 'docs/new-equipment.md'), 'utf8')
  const blocks = (language: string) =>
    [...guide.matchAll(new RegExp('```' + language + '\\r?\\n(.*?)```', 'gs'))].map(([, it]) => it)
  const description = blocks('json').find((it) => it?.includes('format_version')) ?? ''
  const [program = ''] = blocks('python')
  const folder = join(user, 'equipment', 'heat-battery')
  mkdirSync(folder)
  writeFileSync(join(folder, 'battery.py'), program)
  const python = process.platform === 'win32' ? 'python' : 'python3'
  const text = description.replace('"python"', JSON.stringify(python))
  writeFileSync(join(folder, 'equipment.json'), text)

  await place(/^Heat battery/)
  const question = page.getByRole('dialog', { name: /^Start the program of/ })
  await question.getByRole('button', { name: 'Start program' }).click()
  await expect(lookAt('Heat battery')).toHaveAttribute('aria-pressed', 'true')

  // The run begins at midnight, so it takes electricity to store it.
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  await expect.poll(() => trueNumber(`${BATTERY}/power`), { timeout: 30_000 }).toBe(2)
  await expect(mistakes()).toBeEmpty()
})

test('nothing went wrong in the page', () => {
  expect(problems).toEqual([])
})

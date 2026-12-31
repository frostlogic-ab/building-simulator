import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect as usual, test, type ElectronApplication, type Page } from '@playwright/test'
import { goToTime } from './core-clock'
import { launchApp } from './launch'
import { bmsOf, coreOf } from './programs'

// Each building that opens is drawn anew, which takes a while without a graphics card.
test.describe.configure({ mode: 'parallel', timeout: 180_000 })
const expect = usual.configure({ timeout: 30_000 })

let folder: string
let app: ElectronApplication
let page: Page

test.beforeEach(async () => {
  folder = await mkdtemp(join(tmpdir(), 'building-simulator-start-'))
  app = await launchApp({
    BSIM_BUILDING: '',
    BSIM_BUILDINGS_FOLDER: join(folder, 'buildings'),
    BSIM_USER_FOLDER: join(folder, 'user'),
  })
  page = await app.firstWindow()
})

test.afterEach(async () => {
  await app.close()
  await rm(folder, { recursive: true, force: true, maxRetries: 10 })
})

const buildingButton = (name: string) => page.locator('header').getByRole('button', { name })
const chooser = () => page.getByRole('dialog', { name: 'Building templates' })
const template = (name: string) => page.locator('.card').filter({ hasText: name })
const recent = (name: string) => page.locator('.row').filter({ hasText: name })
const start = () => page.getByRole('button', { name: 'Start building' })
const picture = (name: string) => test.info().outputPath(`${name}.png`)

/** Chooses an item of the menu, which must be one that can be chosen now. */
async function choose(item: string): Promise<void> {
  await expect.poll(() => isEnabled(item)).toBe(true)
  await app.evaluate(({ Menu }, id) => {
    ;(Menu.getApplicationMenu()?.getMenuItemById(id)?.click as () => void)()
  }, item)
}

const isEnabled = (item: string) =>
  app.evaluate(({ Menu }, id) => Menu.getApplicationMenu()?.getMenuItemById(id)?.enabled, item)

/** The simulated time, and the true temperature of each room by its room unit. */
function now(): Promise<{ time: string; rooms: Record<string, number> }> {
  return page.evaluate(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    try {
      return await new Promise((resolve, reject) => {
        socket.addEventListener('close', () => reject(new Error('The core has gone')))
        socket.addEventListener('message', ({ data }) => {
          const { type, time, points } = JSON.parse(data)
          if (type !== 'state') return
          const rooms = Object.entries(points).filter(([id]) => id.endsWith('/room-temperature'))
          resolve({ time, rooms: Object.fromEntries(rooms.map(([id, it]) => [id, it.true_value])) })
        })
      })
    } finally {
      socket.close()
    }
  })()`)
}

function isRunning(pid: number): boolean {
  try {
    // Signal 0 only asks whether the process is there.
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

const programs = async () => [await coreOf(app), await bmsOf(app)]

const buildingFile = (building: string, file: string) =>
  JSON.parse(readFileSync(join(folder, 'buildings', building, file), 'utf8')) as unknown

test('starts an office with changed options, and goes on with it from the recent list', async () => {
  await expect(page.getByRole('heading', { name: 'Building templates' })).toBeVisible()
  await expect(page.getByText('Buildings that you have opened will be here.')).toBeVisible()
  const image = template('Office').locator('img')
  await expect
    .poll(() => image.evaluate((it) => (it as unknown as { naturalWidth: number }).naturalWidth))
    .toBeGreaterThan(300)
  expect(await isEnabled('save')).toBe(false)
  await page.screenshot({ path: picture('start-page') })

  await template('Office').click()
  // One more press is enough.
  await expect(start()).toBeFocused()
  await page.getByRole('spinbutton', { name: 'Number of people' }).fill('2')
  await expect(page.getByText('From 7 to 55.')).toBeVisible()
  await expect(start()).toBeDisabled()
  await page.getByRole('spinbutton', { name: 'Number of people' }).fill('25')
  await page.getByRole('textbox', { name: 'Name' }).fill('My office')
  await page.getByRole('combobox', { name: 'Insulation' }).selectOption('better')
  await page.getByRole('combobox', { name: 'From' }).selectOption('08:00')
  await page.screenshot({ path: picture('options') })
  await start().click()

  await expect(buildingButton('My office, Stockholm')).toBeVisible()
  const files = ['building.json', 'constructions.json', 'rooms.json', 'bms/control.json']
  const [building, constructions, rooms, control] = files.map((it) =>
    JSON.stringify(buildingFile('My office', it)),
  )
  expect(building).toContain('"name":"My office"')
  expect(constructions).toContain('"thickness_m":0.3')
  expect(rooms).toContain('"start":"08:00"')
  expect(control).toContain('"start":"08:00"')

  // It is as warm as an office in use, and not as at the start of a cold building.
  const first = await now()
  expect(first.time).toMatch(/^2026-01-1\d/)
  expect(Object.keys(first.rooms).length).toBeGreaterThan(2)
  for (const temperature of Object.values(first.rooms)) {
    expect(temperature).toBeGreaterThan(14)
    expect(temperature).toBeLessThan(26)
  }
  await expect.poll(async () => (await now()).time > first.time).toBe(true)
  const ofFirst = await programs()
  expect(ofFirst.every(isRunning)).toBe(true)

  const day = first.time.slice(0, 10)
  await goToTime(page, `${day}T02:00`)
  const left = await now()

  // Back to the start page.
  await choose('close-building')
  await expect(page.getByRole('heading', { name: 'Building templates' })).toBeVisible()
  await expect(recent('My office')).toContainText('goes on at 02:0')
  expect(ofFirst.filter(isRunning)).toEqual([])
  await page.screenshot({ path: picture('recent') })

  // Another building, as it is.
  await template('Office').click()
  await page.keyboard.press('Enter')
  await expect(buildingButton('Office, Stockholm')).toBeVisible()
  const ofSecond = await programs()

  // And back to the first one, over the building that is open.
  await buildingButton('Office, Stockholm').click()
  await expect(recent('Office').filter({ hasText: 'Open now' })).toHaveCount(1)
  await expect(template('Office')).toContainText('Open now')
  await page.screenshot({ path: picture('chooser') })
  await recent('My office').click()
  await expect(page.getByRole('status').filter({ hasText: 'Opening My office' })).toBeVisible()
  await expect(buildingButton('My office, Stockholm')).toBeVisible()
  const again = await now()
  expect(again.time >= left.time).toBe(true)
  expect(again.time < `${day}T02:30`).toBe(true)
  for (const [room, temperature] of Object.entries(left.rooms)) {
    expect(Math.abs((again.rooms[room] ?? NaN) - temperature)).toBeLessThan(0.1)
  }
  await expect(page.locator('.differences')).toBeHidden()
  // Only its own programs run now.
  const ofThird = await programs()
  expect([...ofFirst, ...ofSecond].filter(isRunning)).toEqual([])
  expect(ofThird.every(isRunning)).toBe(true)
})

test('works with the keyboard, and saves the building as a template', async () => {
  await template('Office').focus()
  await page.keyboard.press('Enter')
  await expect(start()).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(buildingButton('Office, Stockholm')).toBeVisible()

  await buildingButton('Office').focus()
  await page.keyboard.press('Enter')
  await expect(chooser()).toBeFocused()
  await expect(template('Office')).toBeVisible()
  await page.keyboard.press('Tab')
  await expect(chooser().getByRole('button', { name: 'Close' })).toBeFocused()
  await page.keyboard.press('Tab')
  await expect(template('Office')).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(start()).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(chooser()).toBeHidden()
  await expect(buildingButton('Office')).toBeFocused()
  await expect(buildingButton('Office')).toHaveAttribute('aria-expanded', 'false')

  await choose('save-as-template')
  const question = page.getByRole('dialog', { name: 'Save this building as a template' })
  await expect(question.getByRole('textbox', { name: 'Name' })).toHaveValue('Office')
  // The name of the one that comes with the app.
  await page.keyboard.press('Enter')
  await expect(question.getByRole('alert')).toContainText('already a template')
  await question.getByRole('textbox', { name: 'Name' }).fill('Warm office')
  await page.keyboard.press('Enter')
  await expect(question).toBeHidden()
  await expect(page.getByText('“Warm office” is one of your templates now.')).toBeVisible()
  expect(readdirSync(join(folder, 'user/templates'))).toEqual(['warm-office'])

  await buildingButton('Office').click()
  await expect(page.getByRole('heading', { name: 'Your own templates' })).toBeVisible()
  await template('Warm office').click()
  await page.getByRole('textbox', { name: 'Name' }).fill('Copy')
  await page.keyboard.press('Enter')
  await expect(buildingButton('Copy, Stockholm')).toBeVisible()
  expect(existsSync(join(folder, 'buildings/Copy/moments/start.json'))).toBe(true)
})

test('starts a supermarket that is at work from the first moment', async () => {
  const image = template('Supermarket').locator('img')
  await expect
    .poll(() => image.evaluate((it) => (it as unknown as { naturalWidth: number }).naturalWidth))
    .toBeGreaterThan(300)
  await template('Supermarket').click()
  await expect(start()).toBeFocused()
  await page.screenshot({ path: picture('supermarket-options') })
  await start().click()
  await expect(buildingButton('Supermarket, Stockholm')).toBeVisible()

  const first = await now()
  expect(first.time).toMatch(/^2026-01-1\d/)
  // The coldest room with a room unit is the goods reception, at 15 °C.
  expect(Object.keys(first.rooms).length).toBeGreaterThanOrEqual(9)
  for (const temperature of Object.values(first.rooms)) {
    expect(temperature).toBeGreaterThan(13)
    expect(temperature).toBeLessThan(27)
  }
  await expect.poll(async () => (await now()).time > first.time).toBe(true)
  expect((await programs()).every(isRunning)).toBe(true)
  await page.screenshot({ path: picture('supermarket') })
})

import { cp, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect as usual, test, type ElectronApplication, type Page } from '@playwright/test'
import { goToTime } from './core-clock'
import { readFromCore } from './core-commands'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped. Drawing takes a while
// on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 180_000 })

/** The core and the app work out the whole office again after a change, which takes seconds. */
const expect = usual.configure({ timeout: 30_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')
/** The board in the technical room, and its breaker for all of floor 2. */
const BOARD = 'Main switchboard'
const BREAKER = 'main-board-1/breaker-6'
/** The rooms that get their light through it, and the one that does not. */
const DARK = ['lighting-1', 'lighting-2', 'lighting-3'] as const
const LIT = 'lighting-4'

let folder: string
let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(200_000)
  // The office from shortly before eight, so that the core does not have to work out the night.
  folder = await mkdtemp(join(tmpdir(), 'bsim-breaker-'))
  await cp(OFFICE, folder, { recursive: true })
  const file = join(folder, 'building.json')
  const building = JSON.parse(await readFile(file, 'utf8')) as Record<string, unknown>
  await writeFile(file, JSON.stringify({ ...building, start: '2026-01-12T07:50:00' }))
  app = await launchApp({ BSIM_BUILDING: folder })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  // Monday morning, when all lamps are on
  await goToTime(page, '2026-01-12T08:00')
})

test.afterAll(async () => {
  await app.close()
  await rm(folder, { recursive: true, force: true })
})

const panel = () => page.getByRole('complementary', { name: 'Details' })
const choose = (name: string) =>
  page.locator('.look-at').getByRole('button', { name, exact: true }).click()
const picture = (name: string) => page.screenshot({ path: test.info().outputPath(`${name}.png`) })
const equipment = () => page.locator('#equipment-in-3d')
const flows = () => page.locator('#flows-in-3d')
const floorBreaker = () => panel().getByRole('switch', { name: 'Floor board 2' })

test('shows the pulses in the cables of a building at work', async () => {
  await page.locator('.system-el').click()
  await expect(page.locator('.legend')).toContainText('Each pulse is a symbol')
  await expect(flows()).toContainText(/floor board 2 cable: pulses .*, [1-9]\d*\.\d+ kW\./)
  for (const lamp of [...DARK, LIT]) {
    await expect(flows()).toContainText(new RegExp(`${lamp.replace('-', ' ')} cable: pulses`))
  }
  // The boards are named with their power, and small devices have no name.
  for (const name of [BOARD, 'Floor board 2']) {
    const tag = page.locator('#equipment-labels button:not(.no-room)').filter({ hasText: name })
    await expect(tag).toContainText(/\d kW/)
  }
  await expect(
    page.locator('#equipment-labels button').filter({ hasText: 'Room unit' }),
  ).toHaveCount(0)
  await picture('electricity')
})

test('lists the breakers of the board with their load', async () => {
  await choose(BOARD)
  await expect(panel().getByRole('heading', { name: 'Breakers' })).toBeVisible()
  await expect(panel().getByRole('row', { name: /^Power/ })).toContainText('kW')
  await expect(panel().getByRole('row', { name: /^Current L3/ })).toContainText('A')
  await expect(floorBreaker()).toBeChecked()
  await picture('board')
})

test('opens the breaker of the floor', async () => {
  await page.getByRole('button', { name: '1×', exact: true }).click()
  await floorBreaker().click()
  await expect(floorBreaker()).not.toBeChecked()
  // What stops is said at once, for a few seconds.
  await expect(page.getByRole('status').filter({ hasText: 'The breaker is open.' })).toContainText(
    'go dark',
  )
  await expect.poll(async () => (await readFromCore(page, BREAKER))?.true_value).toBe(false)
  await expect(equipment()).toContainText('breaker 6 opened by hand')
  await picture('breaker-open')
})

test('finds the floor dark, and nothing moving in its cables', async () => {
  await choose('Whole building')
  await page.locator('.system-el').click()
  await expect(flows()).toContainText('floor board 2 cable: dark, no power.')
  for (const lamp of DARK) {
    await expect(flows()).toContainText(`${lamp.replace('-', ' ')} cable: dark, no power.`)
  }
  await expect(flows()).toContainText(`${LIT.replace('-', ' ')} cable: pulses moving`)
  await expect(equipment()).toContainText(/Lighting, open office 2: dark/i)
  await expect(equipment()).toContainText(/Lighting, server room: lit/i)
  await picture('dark-floor')
})

test('finds the room units of the floor silent', async () => {
  for (const room of ['open office 2', 'meeting room', 'quiet room']) {
    await expect(equipment()).toContainText(`Room unit, ${room}: dark, no power.`)
  }
  await expect(equipment()).not.toContainText('Room unit, district heating room: dark')
  // Nobody can reach it over the network either.
  await choose('Room unit, meeting room')
  await expect(panel().locator('.status')).toHaveText('No power')
  await panel().getByRole('tab', { name: 'Network' }).click()
  await expect(panel()).toContainText('Silent')
  await picture('room-unit')
  await choose('Whole building')
})

test('has it in the list of activities', async () => {
  const activity = panel().locator('.activity li', { hasText: 'breaker 6' })
  await expect(activity).toContainText('On → Off')
  await expect(activity).toContainText('You')
})

test('gives the floor its power back', async () => {
  await choose(BOARD)
  await floorBreaker().click()
  await expect(floorBreaker()).toBeChecked()
  await expect(flows()).toContainText(/floor board 2 cable: pulses moving/)
  await expect(equipment()).toContainText('breaker 6 closed')
  await expect(equipment()).toContainText(/Lighting, open office 2: lit/i)
})

test('has no errors', () => {
  expect(problems).toEqual([])
})

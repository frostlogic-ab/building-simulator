import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { readFromCore } from './core-commands'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped. Drawing takes a while
// on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 180_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')
const VALVE = 'Heating supply valve, floor 2'

/**
 * The rooms of floor 2, from the one that cools most to the one that cools least. The open office has
 * outside walls on three sides and the meeting room on two. So has the quiet room, but the server room
 * beside it is warm: its servers go on.
 */
const ROOMS = ['Open office 2', 'Meeting room', 'Quiet room', 'Server room'] as const

let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  app = await launchApp({ BSIM_BUILDING: OFFICE })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  await app.close()
})

const panel = () => page.getByRole('complementary', { name: 'Details' })
const choose = (name: string) =>
  page.locator('.look-at').getByRole('button', { name, exact: true }).click()
const speed = (name: string) => page.getByRole('button', { name, exact: true })
const picture = (name: string) => page.screenshot({ path: test.info().outputPath(`${name}.png`) })

/** What the tags in the 3D view say, in the order of `ROOMS`. */
const temperatures = () =>
  Promise.all(
    ROOMS.map(async (room) => {
      const tag = page.locator('#room-labels button', { hasText: room })
      return Number(/(\d+\.\d) °C$/.exec(await tag.innerText())?.[1] ?? NaN)
    }),
  )

/**
 * The same for the three rooms with radiators, straight from the core. The tags show only tenths of a
 * degree, which is as much as two of the rooms can be apart.
 */
const inCore = () =>
  Promise.all(
    [1, 2, 3].map(async (unit) => {
      const point = await readFromCore(page, `room-unit-${String(unit)}/room-temperature`)
      return Number(point?.true_value)
    }),
  )

/** The simulated time, as hours after the midnight that the building starts at. */
async function hours(): Promise<number> {
  const time = await page.evaluate<string>(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    const state = await new Promise((resolve, reject) => {
      socket.addEventListener('close', () => reject(new Error('The core has gone')))
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data)
        if (message.type === 'state') resolve(message)
      })
    })
    socket.close()
    return state.time
  })()`)
  return (Date.parse(`${time.slice(0, 19)}Z`) - Date.parse('2026-01-12T00:00:00Z')) / 3_600_000
}

let before: number[] = []
let beforeInCore: number[] = []

test('makes it a cold night', async () => {
  // The night of the template is mild, and the tags show tenths of a degree.
  const outdoors = panel().getByRole('slider', { name: 'Outdoor temperature' })
  await outdoors.focus()
  await page.keyboard.press('Home')
  await expect(outdoors).toHaveValue('-25')
})

test('turns off the heating for the floor', async () => {
  await speed('Pause').click()
  before = await temperatures()
  beforeInCore = await inCore()
  // Every room with radiators has the temperature that it is heated to.
  for (const temperature of before.slice(0, 3)) expect(Math.abs(temperature - 21)).toBeLessThan(0.6)

  await choose(VALVE)
  const valve = panel().getByRole('switch', { name: 'Valve open' })
  await expect(valve).toBeChecked()
  await picture('heating-on')
  await valve.click()
  await expect(valve).not.toBeChecked()
  await expect
    .poll(async () => (await readFromCore(page, 'floor-2-supply-valve/open'))?.true_value)
    .toBe(false)
  await expect(page.locator('#equipment-in-3d')).toContainText(`${VALVE}: valve closed`)
})

test('finds the rooms cooling, each at its own pace', async () => {
  await choose('Whole building')
  await speed('600×').click()
  // Monday morning, before people, the sun and the ventilation come at seven. The BMS has asked for
  // 21 °C in every room since four.
  await expect.poll(hours, { timeout: 150_000, intervals: [500] }).toBeGreaterThan(6.4)
  await speed('Pause').click()
  expect(await hours()).toBeLessThan(7)
  await expect
    .poll(async () => (await readFromCore(page, 'room-unit-1/setpoint'))?.commanded)
    .toBe(21)

  expect((await readFromCore(page, 'outdoor/temperature'))?.true_value).toBeCloseTo(-25, 1)

  const after = await temperatures()
  const lost = before.map((temperature, i) => temperature - (after[i] ?? NaN))
  const words = ROOMS.map((room, i) => `${room} ${(lost[i] ?? NaN).toFixed(1)} °C`).join(', ')
  test.info().annotations.push({ type: 'colder without heating', description: words })
  console.log(`Colder after ${(await hours()).toFixed(1)} h without heating: ${words}`)
  await picture('heating-off')

  // The tags say what the core has.
  const afterInCore = await inCore()
  for (const [i, temperature] of afterInCore.entries()) {
    expect(Math.abs((after[i] ?? NaN) - temperature)).toBeLessThan(0.06)
  }
  // The three rooms with radiators are colder, and no two of them by as much.
  const [open = NaN, meeting = NaN, quiet = NaN] = beforeInCore.map(
    (temperature, i) => temperature - (afterInCore[i] ?? NaN),
  )
  expect(quiet).toBeGreaterThan(1.5)
  expect(open).toBeGreaterThan(quiet + 1)
  expect(open).toBeGreaterThan(meeting + 0.5)
  // These two lose nearly as much, and the switchboard of the floor warms the meeting room a little.
  expect(meeting).toBeGreaterThan(quiet + 0.05)
  // The server room has no radiator. Its servers warm it, and its cooler holds it at 22 °C.
  expect(Math.abs(lost[3] ?? NaN)).toBeLessThan(1)
})

test('has no errors', () => {
  expect(problems).toEqual([])
})

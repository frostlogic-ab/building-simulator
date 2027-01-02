import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Locator, type Page } from '@playwright/test'
import { goToTime } from './core-clock'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

const file = join(import.meta.dirname, '../../equipment/ahu/equipment.json')
const { sensors } = JSON.parse(readFileSync(file, 'utf8')) as {
  sensors: { id: string; range: { unit: string }; accuracy: { rounding: number } }[]
}

let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  app = await launchApp()
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  await app.close()
})

const list = () => page.locator('.look-at')
const choice = (name: string) => list().getByRole('button', { name, exact: true })
const sensorLabels = () => page.locator('#sensor-labels li')
const roomTag = () => page.locator('#room-labels button')
const brackets = (which: 'selected' | 'hovered') => page.locator(`#brackets .${which}`)

/** Waits until something in the picture stands still, and gives its place. */
async function placeOf(it: Locator) {
  await expect(it).toBeVisible()
  let before = await it.boundingBox()
  await expect
    .poll(
      async () => {
        const [last, now] = [before, await it.boundingBox()]
        before = now
        if (!last || !now) return false
        return Math.hypot(now.x - last.x, now.y - last.y) < 0.2
      },
      { intervals: [400], timeout: 30_000 },
    )
    .toBe(true)
  if (!before) throw new Error('It is not in the picture')
  return before
}

/** How far the tag of the room is from where it was, which tells whether the camera has moved. */
async function distanceFrom(before: { x: number; y: number }): Promise<number> {
  const now = await roomTag().boundingBox()
  return now ? Math.hypot(now.x - before.x, now.y - before.y) : NaN
}

/** A place in the picture on the unit, which is right below its tag. */
async function placeOnUnit(): Promise<[number, number]> {
  await page.getByRole('button', { name: 'Ventilation' }).click()
  const tag = page.locator('#equipment-labels button', { hasText: 'Air handling unit' })
  const { x, y, width, height } = await placeOf(tag)
  return [x + width / 2, y + height + 20]
}

async function expectWholeBuilding(): Promise<void> {
  await expect(sensorLabels()).toHaveCount(0)
  await expect(choice('Whole building')).toHaveAttribute('aria-pressed', 'true')
  await expect(brackets('selected')).toHaveAttribute('d', '')
}

test('puts brackets around the equipment under the pointer', async () => {
  const [x, y] = await placeOnUnit()
  await expect(brackets('hovered')).toHaveAttribute('d', '')
  await page.mouse.move(x, y)
  await expect(brackets('hovered')).toHaveAttribute('d', /^M/)
  await expect(page.locator('#stage')).toHaveCSS('cursor', 'pointer')
})

test('selects the unit, shows all its sensors with units, and goes back with Escape', async () => {
  const [x, y] = await placeOnUnit()
  const before = await placeOf(roomTag())

  await page.mouse.click(x, y)
  await expect(choice('Air handling unit')).toHaveAttribute('aria-pressed', 'true')
  await expect(brackets('selected')).toHaveAttribute('d', /^M/)
  await expect(sensorLabels()).toHaveCount(sensors.length)
  for (const { id, range } of sensors) {
    const name = id.replaceAll('-', ' ')
    const label = sensorLabels().filter({ hasText: new RegExp(`^${name} `, 'i') })
    await expect(label).toHaveText(new RegExp(` −?\\d+(\\.\\d+)? ${range.unit}$`))
    await expect(label).toBeInViewport({ ratio: 1 })
  }

  await page.keyboard.press('Escape')
  await expectWholeBuilding()
  // The camera is back where it was.
  await expect.poll(() => distanceFrom(before), { timeout: 30_000 }).toBeLessThan(3)
})

test('has the labels beside each other when the camera has arrived', async () => {
  await choice('Air handling unit').click()
  await placeOf(sensorLabels().first())
  const boxes = await Promise.all((await sensorLabels().all()).map((it) => it.boundingBox()))
  boxes.forEach((a, i) => {
    for (const b of boxes.slice(i + 1)) {
      if (!a || !b) throw new Error('A label is not in the picture')
      const wide = Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x)
      const high = Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y)
      expect(Math.min(wide, high)).toBeLessThanOrEqual(0)
    }
  })
})

test('goes back with a click beside the unit', async () => {
  // Between the list of systems and the labels, where there is only glass and sky.
  await page.mouse.click(230, 70)
  await expectWholeBuilding()
})

test('chooses equipment from the list with the keyboard', async () => {
  await choice('Whole building').focus()
  await page.keyboard.press('Tab')
  await expect(choice('Open office')).toBeFocused()
  await page.keyboard.press('Tab')
  await expect(choice('Air handling unit')).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(sensorLabels()).toHaveCount(sensors.length)
  await expect(page.getByRole('list', { name: 'Sensors of Air handling unit' })).toHaveCount(1)
  await expect(sensorLabels().first()).toBeVisible()

  await page.keyboard.press('Tab')
  await page.keyboard.press('Space')
  await expect(choice('Room unit')).toHaveAttribute('aria-pressed', 'true')
  await expect(sensorLabels()).toHaveText([
    /^Room temperature \d+\.\d °C$/,
    /^CO₂ \d+ ppm$/,
    /^Humidity \d+\.\d %$/,
    /^Cold surface \d+\.\d °C$/,
  ])
  await page.keyboard.press('Escape')
  await expectWholeBuilding()
})

test('shows what the sensors measure, as it is in the core', async () => {
  await goToTime(page, '2026-01-12T12:00')
  await choice('Air handling unit').click()
  const measured = await page.evaluate<Record<string, number>>(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    const state = await new Promise((resolve) => {
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data)
        if (message.type === 'state') resolve(message)
      })
    })
    socket.close()
    return Object.fromEntries(
      Object.entries(state.points).map(([id, values]) => [id, values.measured]),
    )
  })()`)
  for (const [i, { id, range, accuracy }] of sensors.entries()) {
    const value = measured[`ahu-1/${id}`] ?? NaN
    // With as many decimals as the sensor has, but no more than two.
    const decimals = Math.min(2, Math.max(0, Math.ceil(-Math.log10(accuracy.rounding))))
    const text = value.toFixed(decimals).replace('-', '−')
    await expect(sensorLabels().nth(i).locator('b')).toHaveText(`${text} ${range.unit}`)
  }
  await page.keyboard.press('Escape')
})

test('opens a room in a view of its own', async () => {
  const before = await placeOf(roomTag())
  await roomTag().click()
  await expect(choice('Open office')).toHaveAttribute('aria-pressed', 'true')
  await expect(brackets('selected')).toHaveAttribute('d', /^M/)
  await expect.poll(() => distanceFrom(before), { timeout: 30_000 }).toBeGreaterThan(20)
  await page.keyboard.press('Escape')
  await expectWholeBuilding()
})

test('has no errors', () => {
  expect(problems).toEqual([])
})

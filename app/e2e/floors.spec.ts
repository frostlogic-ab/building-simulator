import { cpus } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Locator, type Page } from '@playwright/test'
import { launchApp } from './launch'

/** What draws when a computer, such as one that runs the tests on GitHub, has no graphics card. */
const NO_CARD = /SwiftShader|Basic Render|llvmpipe|Paravirtual/i

// Drawing takes a while on a computer without a graphics card. Another program can slow down the
// picture for a moment, but not in three starts in a row.
test.describe.configure({ mode: 'serial', timeout: 120_000, retries: 2 })

const OFFICE = join(import.meta.dirname, '../../templates/office')

/** The rooms of the office by floor, from the top. Each has a tag in the picture. */
const FLOORS = {
  'Floor 2': ['Open office 2', 'Meeting room', 'Quiet room', 'Server room'],
  Basement: ['District heating room'],
}
const ROOMS = Object.values(FLOORS).flat()

let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  problems.length = 0
  app = await launchApp({ BSIM_BUILDING: OFFICE })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  page.on('console', (message) => {
    if (message.type() === 'error') problems.push(message.text())
  })
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  await app.close()
})

const floors = () => page.getByRole('group', { name: 'Show floors up to' })
const floor = (name: string) => floors().getByRole('button', { name, exact: true })
const tag = (room: string) => page.locator('#room-labels button', { hasText: room })
const choice = (name: string) => page.locator('.look-at').getByRole('button', { name, exact: true })
const heading = (name: string) => page.locator('#right').getByRole('heading', { name, exact: true })

/** Waits until something in the picture stands still, and gives its place. */
async function placeOf(it: Locator) {
  await expect(it).toBeVisible()
  const places: Awaited<ReturnType<Locator['boundingBox']>>[] = []
  await expect
    .poll(
      async () => {
        places.push(await it.boundingBox())
        // The first time there is none before it, because the camera may be about to leave.
        const [now, last] = places.toReversed()
        return last && now ? Math.hypot(now.x - last.x, now.y - last.y) < 0.2 : false
      },
      { intervals: [400], timeout: 30_000 },
    )
    .toBe(true)
  const place = places.at(-1)
  if (!place) throw new Error('It is not in the picture')
  return place
}

test('has the floors of the building file, and a tag with a temperature for every room', async () => {
  await expect(floors().getByRole('button')).toHaveText(['Roof', ...Object.keys(FLOORS)])
  await expect(floor('Roof')).toHaveAttribute('aria-pressed', 'true')
  await expect(page.locator('#room-labels button')).toHaveCount(ROOMS.length)
  for (const room of ROOMS) await expect(tag(room)).toHaveText(/\d+\.\d °C$/)
})

test('is cut open at each floor, and gets its roof back', async () => {
  const stage = page.locator('#stage')
  let before = await stage.screenshot()
  const names = Object.keys(FLOORS)
  for (const [i, name] of names.entries()) {
    await floor(name).click()
    await expect(floor(name)).toHaveAttribute('aria-pressed', 'true')
    // Only the rooms of this floor and those below it are left.
    const left = Object.values(FLOORS).slice(i).flat()
    await expect(page.locator('#room-labels button')).toHaveCount(left.length)
    for (const room of left) await placeOf(tag(room))
    const after = await stage.screenshot()
    expect(after.equals(before)).toBe(false)
    before = after
  }
  await floor('Roof').click()
  await expect(page.locator('#room-labels button')).toHaveCount(ROOMS.length)
})

test('selects a room on a lower floor, in the picture and by its tag', async () => {
  await floor('Floor 2').click()
  await placeOf(tag('District heating room'))
  await tag('District heating room').click()
  await expect(heading('District heating room')).toBeVisible()
  await expect(choice('District heating room')).toHaveAttribute('aria-pressed', 'true')
  // The floors stay as they were.
  await expect(floor('Floor 2')).toHaveAttribute('aria-pressed', 'true')
  await page.keyboard.press('Escape')
  await expect(heading('Building')).toBeVisible()

  await floor('Roof').click()
  const { x, y } = await placeOf(tag('District heating room'))
  await page.mouse.click(x + 40, y - 12)
  await expect(heading('District heating room')).toBeVisible()
  await page.keyboard.press('Escape')
})

test('gives a floor back when a room on it is chosen, and lets go of one that is cut away', async () => {
  await floor('Basement').click()
  await expect(tag('Meeting room')).toHaveCount(0)
  await choice('Meeting room').click()
  await expect(heading('Meeting room')).toBeVisible()
  await expect(floor('Floor 2')).toHaveAttribute('aria-pressed', 'true')
  await expect(tag('Meeting room')).toHaveCount(1)

  await floor('Basement').click()
  await expect(heading('Building')).toBeVisible()
  await expect(choice('Whole building')).toHaveAttribute('aria-pressed', 'true')
  await floor('Roof').click()
})

test('closes the front of the building', async () => {
  const front = page.getByRole('switch', { name: 'Front wall' })
  await placeOf(tag('Open office 2'))
  const open = await page.locator('#stage').screenshot()
  await expect(front).not.toBeChecked()
  await front.check()
  await expect
    .poll(async () => (await page.locator('#stage').screenshot()).equals(open))
    .toBe(false)
  await front.uncheck()
})

test('draws 30 frames per second or more with the floor and the basement in view', async () => {
  const card = await page.evaluate<string>(`(() => {
    const gl = document.createElement('canvas').getContext('webgl2')
    const names = gl?.getExtension('WEBGL_debug_renderer_info')
    return names ? String(gl.getParameter(names.UNMASKED_RENDERER_WEBGL)) : 'Basic Render'
  })()`)
  await floor('Floor 2').click()
  await placeOf(tag('District heating room'))
  const { rate, width, height } = await page.evaluate<{
    rate: number
    width: number
    height: number
  }>(`new Promise((resolve) => {
    const { width, height } = document.querySelector('#stage')
    const start = performance.now()
    let frames = 0
    const next = (now) => {
      frames += 1
      if (now - start < 4000) requestAnimationFrame(next)
      else resolve({ rate: (frames * 1000) / (now - start), width, height })
    }
    requestAnimationFrame(next)
  })`)
  const renderer = await page.locator('#stage').getAttribute('data-renderer')
  test.info().annotations.push({
    type: 'frame rate',
    description:
      `${rate.toFixed(0)} frames per second at ${String(width)} x ${String(height)} pixels ` +
      `with ${renderer ?? ''} on ${card}, ${cpus()[0]?.model.trim() ?? ''}`,
  })
  if (!NO_CARD.test(card)) expect(rate).toBeGreaterThanOrEqual(30)
  await floor('Roof').click()
})

test('has no errors', () => {
  expect(problems).toEqual([])
})

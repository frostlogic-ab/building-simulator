import { cpus } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Locator, type Page } from '@playwright/test'
import { launchApp } from './launch'
import { untilSharp } from './resolution'

/** What draws when a computer, such as one that runs the tests on GitHub, has no graphics card. */
const NO_CARD = /SwiftShader|Basic Render|llvmpipe|Paravirtual/i

// Drawing takes a while on a computer without a graphics card. Another program can slow down the
// picture for a moment, but not in three starts in a row.
test.describe.configure({ mode: 'serial', timeout: 120_000, retries: 2 })

const OFFICE = join(import.meta.dirname, '../../templates/office')

/** The rooms of the office by floor, from the top. Each has a tag in the picture. */
const FLOORS = {
  'Floor 4': ['Fan room'],
  'Floor 3': ['Open office 3', 'Boardroom', 'Project studio'],
  'Floor 2': ['Open office 2', 'Meeting room', 'Quiet room', 'Server room'],
  'Floor 1': ['Reception', 'Restaurant', 'Kitchen', 'Cold room', 'Freezer room'],
  Basement: ['District heating room', 'Electrical room', 'Water room', 'Cooling plant'],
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
  const names = Object.keys(FLOORS)
  for (const [i, name] of names.entries()) {
    await floor(name).click()
    await expect(floor(name)).toHaveAttribute('aria-pressed', 'true')
    // Only the rooms of this floor and those below it are left.
    const left = Object.values(FLOORS).slice(i).flat()
    await expect(page.locator('#room-labels button')).toHaveCount(left.length)
    for (const room of left) await expect(tag(room)).toBeVisible()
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

test('keeps the list of equipment in reach above the floors in a low window', async () => {
  const resize = (width: number, height: number) =>
    app.evaluate(
      ({ BrowserWindow }, size) => {
        BrowserWindow.getAllWindows()[0]?.setContentSize(...size)
      },
      [width, height] as [number, number],
    )
  const [width, height] = await page.evaluate<[number, number]>('[innerWidth, innerHeight]')
  // With the legend of a system, which takes some of the height too.
  await page.locator('.system-air').click()
  for (const low of [700, 600, 480]) {
    await resize(1280, low)
    await expect.poll(() => page.evaluate('innerHeight')).toBe(low)
    const list = await page.locator('.look-at').boundingBox()
    const cut = await page.locator('#stage-panel .cut').boundingBox()
    if (!list || !cut) throw new Error('The list or the floors are gone')
    expect.soft(list.height, `The list in a window of ${String(low)} pixels`).toBeGreaterThan(90)
    expect.soft(cut.y, `The floors in that window`).toBeGreaterThanOrEqual(list.y + list.height - 1)
    // What a hand can click is not covered by anything, or this waits until its time is up.
    await choice('Meeting room').click({ timeout: 10_000 })
    await expect(heading('Meeting room')).toBeVisible()
    await floor('Basement').click({ timeout: 10_000 })
    await expect(floor('Basement')).toHaveAttribute('aria-pressed', 'true')
    await floor('Roof').click({ timeout: 10_000 })
    await choice('Whole building').click({ timeout: 10_000 })
  }
  await resize(width, height)
  await expect.poll(() => page.evaluate('innerHeight')).toBe(height)
  await page.locator('.system-all').click()
})

/**
 * The share of the pixels in a part of the window that differ clearly between two pictures. Snow and
 * moving air change only a few.
 */
async function changed(before: Buffer, after: Buffer): Promise<number> {
  return app.evaluate(
    ({ nativeImage }, pictures) => {
      const [a, b] = pictures.map((it) =>
        nativeImage.createFromBuffer(Buffer.from(it, 'base64')).toBitmap(),
      )
      if (!a || a.length !== b?.length) throw new Error('The pictures have another size')
      let count = 0
      for (let i = 0; i < a.length; i += 4) {
        const away = [0, 1, 2].map((k) => Math.abs((a[i + k] ?? 0) - (b[i + k] ?? 0)))
        if (Math.max(...away) > 25) count += 1
      }
      return count / (a.length / 4)
    },
    [before.toString('base64'), after.toString('base64')],
  )
}

test('closes the front of the building with its glass, and opens it again', async () => {
  const front = page.getByRole('switch', { name: 'Front wall' })
  const system = (name: string) => page.locator('.systems').getByRole('button', { name })
  const { x, y } = await placeOf(tag('Server room'))
  // The air of the server room cooler would move through the picture.
  await system('Building only').click()
  // The inside of the server room, where the lamps are always on.
  const clip = { x: x - 8, y: y - 50, width: 90, height: 45 }
  const look = () => page.screenshot({ clip })
  // A sharper picture differs from the one before it, whatever is in it.
  await untilSharp(page)

  await expect(front).not.toBeChecked()
  const open = await look()
  // Without this, the checks below could pass because of what moves in the picture.
  await page.waitForTimeout(700)
  expect(await changed(open, await look())).toBeLessThan(0.05)
  await front.check()
  // The posts and the frames of the glass stand before the room, which is still seen between them.
  await expect.poll(async () => changed(open, await look())).toBeGreaterThan(0.18)
  await front.uncheck()
  await expect.poll(async () => changed(open, await look())).toBeLessThan(0.05)
  await system('Everything').click()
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

import { cp, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { cpus, tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { goToTime } from './core-clock'
import { launchApp } from './launch'
import { untilSharp } from './resolution'

/** What draws when a computer, such as one that runs the tests on GitHub, has no graphics card. */
const NO_CARD = /SwiftShader|Basic Render|llvmpipe|Paravirtual/i

// Drawing takes a while on a computer without a graphics card. Another program can slow down the
// picture for a moment, but not in three starts in a row.
test.describe.configure({ mode: 'serial', timeout: 120_000, retries: 2 })

const SUPERMARKET = join(import.meta.dirname, '../../templates/supermarket')

let folder: string
let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  problems.length = 0
  // The store from shortly before noon, so that the core does not have to work out the morning.
  folder = await mkdtemp(join(tmpdir(), 'bsim-store-'))
  await cp(SUPERMARKET, folder, { recursive: true })
  const file = join(folder, 'building.json')
  const building = JSON.parse(await readFile(file, 'utf8')) as Record<string, unknown>
  await writeFile(file, JSON.stringify({ ...building, start: '2026-01-12T11:58:00' }))
  app = await launchApp({ BSIM_BUILDING: folder })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  page.on('console', (message) => {
    if (message.type() === 'error') problems.push(message.text())
  })
  await isDrawn()
  await goToTime(page, '2026-01-12T12:00')
})

test.afterAll(async () => {
  await app.close()
  await rm(folder, { recursive: true, force: true })
})

const isDrawn = () =>
  expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
const floor = (name: string) =>
  page.getByRole('group', { name: 'Show floors up to' }).getByRole('button', { name, exact: true })
const tag = (room: string) => page.locator('#room-labels button', { hasText: room })
const choice = (name: string) => page.locator('.look-at').getByRole('button', { name, exact: true })
const heading = (name: string) => page.locator('#right').getByRole('heading', { name, exact: true })
const front = () => page.getByRole('switch', { name: 'Front wall' })

/** A part of the window, in pixels from its upper left corner. */
interface Edges {
  left: number
  right: number
  top: number
  bottom: number
}

/** The part of the picture that the bars and the panels leave free. */
const free = () =>
  page.evaluate<Edges>(`(() => {
    const box = (selector) => document.querySelector(selector).getBoundingClientRect()
    return {
      left: box('nav').right,
      right: box('#right').left,
      top: box('header').bottom,
      bottom: box('footer').top,
    }
  })()`)

/** Around all corners of the store in the picture, with its walls and the edge of its roof. */
async function corners(): Promise<Edges> {
  interface Box {
    position: { x_m: number; y_m: number; z_m: number }
    size: { width_m: number; depth_m: number; height_m: number }
  }
  const { rooms } = JSON.parse(await readFile(join(folder, 'rooms.json'), 'utf8')) as {
    rooms: Box[]
  }
  const { projection, width, height } = await page.evaluate<{
    projection: string
    width: number
    height: number
  }>(`(() => {
    const { dataset, clientWidth, clientHeight } = document.querySelector('#stage')
    return { projection: dataset.projection, width: clientWidth, height: clientHeight }
  })()`)
  const matrix = projection.split(' ').map(Number)
  const [WALL, ROOF] = [0.4, 0.8]
  const spots = rooms.flatMap(({ position, size }) =>
    [position.x_m - WALL, position.x_m + size.width_m + WALL].flatMap((x) =>
      [position.y_m - WALL, position.y_m + size.depth_m + WALL].flatMap((north) =>
        [position.z_m, position.z_m + size.height_m + ROOF].map((up) => {
          const [a = 0, b = 0, , w = 1] = [0, 1, 2, 3].map((row) =>
            [x, up, -north, 1].reduce((sum, it, i) => sum + it * (matrix[i * 4 + row] ?? 0), 0),
          )
          return [((a / w + 1) / 2) * width, ((1 - b / w) / 2) * height] as const
        }),
      ),
    ),
  )
  const [across, down] = [spots.map(([x]) => x), spots.map(([, y]) => y)]
  return {
    left: Math.min(...across),
    right: Math.max(...across),
    top: Math.min(...down),
    bottom: Math.max(...down),
  }
}

/** Around all that differs between two pictures of the window. */
function aroundChanges(before: Buffer, after: Buffer): Promise<Edges> {
  return app.evaluate(
    ({ nativeImage }, pictures) => {
      const [a, b] = pictures.map((it) => nativeImage.createFromBuffer(Buffer.from(it, 'base64')))
      if (!a || !b) throw new Error('There are no two pictures')
      const { width, height } = a.getSize()
      const [old, now] = [a.toBitmap(), b.toBitmap()]
      if (old.length !== now.length) throw new Error('The pictures have another size')
      const [columns, rows] = [new Map<number, number>(), new Map<number, number>()]
      for (let i = 0; i < old.length; i += 4) {
        const away = [0, 1, 2].map((k) => Math.abs((old[i + k] ?? 0) - (now[i + k] ?? 0)))
        if (Math.max(...away) < 30) continue
        const [x, y] = [(i / 4) % width, Math.floor(i / 4 / width)]
        columns.set(x, (columns.get(x) ?? 0) + 1)
        rows.set(y, (rows.get(y) ?? 0) + 1)
      }
      // A single pixel can be a flake of snow.
      const ends = (counts: Map<number, number>, all: number) => {
        const places = [...counts].filter(([, count]) => count > 3).map(([place]) => place)
        return [Math.min(all, ...places), Math.max(0, ...places)] as const
      }
      const [[left, right], [top, bottom]] = [ends(columns, width), ends(rows, height)]
      return { left, right, top, bottom }
    },
    [before.toString('base64'), after.toString('base64')],
  )
}

/** The picture of the store alone, without the bars, the panels and the tags over it. */
async function look(): Promise<Buffer> {
  // What was faded or cut is there, and the picture is as sharp as it gets.
  await page.waitForTimeout(1500)
  const { left, right, top, bottom } = await free()
  return page.screenshot({ clip: { x: left, y: top, width: right - left, height: bottom - top } })
}

const windows = [
  ['wide', 1440, 900],
  ['narrow', 860, 700],
] as const

for (const [name, width, height] of windows) {
  test(`opens with the whole store in a ${name} window`, async () => {
    await app.evaluate(
      ({ BrowserWindow }, size) => {
        BrowserWindow.getAllWindows()[0]?.setContentSize(...size)
      },
      [width, height] as [number, number],
    )
    await expect.poll(() => page.evaluate('innerWidth')).toBe(width)
    await page.evaluate('void setTimeout(() => location.reload())')
    await page.waitForEvent('load')
    await isDrawn()
    await page.locator('.systems').getByRole('button', { name: 'Building only' }).click()
    await untilSharp(page)

    // The front and the open half of the roof go from one end of the store to the other.
    await expect(front()).not.toBeChecked()
    const open = await look()
    await front().check()
    const store = await aroundChanges(open, await look())
    await front().uncheck()
    const { left, right, top, bottom } = await free()
    const [across, high] = [right - left, bottom - top]
    expect(store.left).toBeGreaterThan(2)
    expect(store.right).toBeLessThan(across - 2)
    expect(store.top).toBeGreaterThan(2)
    expect(store.bottom).toBeLessThan(high - 2)
    // The floor above the back rooms is the highest part, and does not change with the front.
    const all = await corners()
    expect(all.left).toBeGreaterThan(left)
    expect(all.right).toBeLessThan(right)
    expect(all.top).toBeGreaterThan(top)
    expect(all.bottom).toBeLessThan(bottom)
    // The corners are where the store is drawn.
    expect(Math.abs(all.left - left - store.left)).toBeLessThan(0.05 * across)
    expect(Math.abs(all.right - left - store.right)).toBeLessThan(0.05 * across)
    // It is also no small thing in the middle.
    expect(store.right - store.left).toBeGreaterThan(0.7 * across)
    await page.screenshot({ path: test.info().outputPath(`store-${name}.png`) })
  })
}

test('shows the tag of a room at the back only when nothing is in front of it', async () => {
  const [width, height] = [1440, 900]
  await app.evaluate(
    ({ BrowserWindow }, size) => {
      BrowserWindow.getAllWindows()[0]?.setContentSize(...size)
    },
    [width, height] as [number, number],
  )
  await page.locator('.systems').getByRole('button', { name: 'Everything' }).click()
  await choice('Whole building').click()
  await expect(tag('Shop floor')).toBeVisible()
  await expect(tag('Bakery')).toHaveCount(0)
  await expect(tag('Staff room')).toHaveCount(0)
})

test('takes the roof away', async () => {
  await floor('Floor 2').click()
  await expect(floor('Floor 2')).toHaveAttribute('aria-pressed', 'true')
  await expect(tag('Staff room')).toHaveCount(1)
  await expect(tag('Plant room')).toHaveCount(1)
  // The bakery is below the staff room.
  await expect(tag('Bakery')).toHaveCount(0)

  await floor('Floor 1').click()
  await expect(tag('Bakery')).toHaveCount(1)
  await expect(tag('Staff room')).toHaveCount(0)
  await floor('Roof').click()
})

test('selects the plant room', async () => {
  await floor('Floor 2').click()
  await choice('Plant room').click()
  await expect(heading('Plant room')).toBeVisible()
  await expect(choice('Plant room')).toHaveAttribute('aria-pressed', 'true')
  await page.keyboard.press('Escape')
  await expect(heading('Building')).toBeVisible()
  await floor('Roof').click()
})

test('draws 30 frames per second or more with the whole store in view', async () => {
  const card = await page.evaluate<string>(`(() => {
    const gl = document.createElement('canvas').getContext('webgl2')
    const names = gl?.getExtension('WEBGL_debug_renderer_info')
    return names ? String(gl.getParameter(names.UNMASKED_RENDERER_WEBGL)) : 'Basic Render'
  })()`)
  await page.locator('.systems').getByRole('button', { name: 'Everything' }).click()
  await page.waitForTimeout(3000)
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
  test.info().annotations.push({
    type: 'frame rate',
    description:
      `${rate.toFixed(0)} frames per second at ${String(width)} x ${String(height)} pixels ` +
      `on ${card}, ${cpus()[0]?.model.trim() ?? ''}`,
  })
  if (!NO_CARD.test(card)) expect(rate).toBeGreaterThanOrEqual(30)
})

test('has no errors', () => {
  expect(problems).toEqual([])
})

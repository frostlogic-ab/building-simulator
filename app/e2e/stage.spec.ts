import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { goToTime } from './core-clock'
import { launchApp } from './launch'

/** What draws when a computer, such as one that runs the tests on GitHub, has no graphics card. */
const NO_CARD = /SwiftShader|Basic Render|llvmpipe|Paravirtual/i

// Drawing takes a while on a computer without a graphics card. Another program can also slow down
// a frame, but not in three starts in a row. A shader that is made too late does that every time.
test.describe.configure({ mode: 'serial', timeout: 120_000, retries: 2 })

let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  problems.length = 0
  app = await launchApp({ BSIM_FORCE_WEBGL: '1' })
  page = await app.firstWindow()
  page.on('console', (message) => {
    if (message.type() === 'error') problems.push(message.text())
  })
  page.on('pageerror', (error) => problems.push(error.message))
  // Once more, now that nothing that it says can be missed.
  await page.waitForLoadState()
  await page.evaluate('void setTimeout(() => location.reload())')
  await page.waitForEvent('load')
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  await app.close()
})

/**
 * The part of the 3D view between the bars and the panel. They lie on top of it, and the clock in
 * them changes all the time.
 */
async function freePicture(): Promise<Buffer> {
  const clip = await page.evaluate<{
    x: number
    y: number
    width: number
    height: number
  }>(`(() => {
    const box = (selector) => document.querySelector(selector).getBoundingClientRect()
    const [x, y] = [box('nav').right, box('header').bottom]
    return { x, y, width: box('#right').left - x, height: box('footer').top - y }
  })()`)
  return page.screenshot({ clip })
}

/** The mean brightness from 0 to 255 of a part of `freePicture`, given as shares of its size. */
async function brightness(left: number, top: number, right: number, bottom: number) {
  const image = (await freePicture()).toString('base64')
  return app.evaluate(
    ({ nativeImage }, [data, ...part]) => {
      const picture = nativeImage.createFromBuffer(Buffer.from(data, 'base64'))
      const { width, height } = picture.getSize()
      const [x0, y0, x1, y1] = part
      const pixels = picture
        .crop({
          x: Math.round(x0 * width),
          y: Math.round(y0 * height),
          width: Math.round((x1 - x0) * width),
          height: Math.round((y1 - y0) * height),
        })
        .toBitmap()
      let sum = 0
      for (let i = 0; i < pixels.length; i += 4) {
        sum += ((pixels[i] ?? 0) + (pixels[i + 1] ?? 0) + (pixels[i + 2] ?? 0)) / 3
      }
      return sum / (pixels.length / 4)
    },
    [image, left, top, right, bottom] as const,
  )
}

/** The snow beside the building, and the inside of the room. */
const SNOW = [0.02, 0.76, 0.1, 0.82] as const
const ROOM = [0.32, 0.66, 0.6, 0.8] as const

test('draws with WebGL when it is asked to', async () => {
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', 'WebGL 2')
})

test('has bright snow at noon, a lit room when it gets dark, and lamps off at night', async () => {
  await goToTime(page, '2026-01-12T12:00')
  await expect.poll(() => brightness(...SNOW), { timeout: 30_000 }).toBeGreaterThan(130)
  await goToTime(page, '2026-01-12T17:30')
  await expect.poll(() => brightness(...SNOW), { timeout: 30_000 }).toBeLessThan(105)
  const lit = await brightness(...ROOM)
  expect(lit).toBeGreaterThan((await brightness(...SNOW)) + 20)
  await goToTime(page, '2026-01-12T20:00')
  await expect.poll(() => brightness(...ROOM), { timeout: 30_000 }).toBeLessThan(lit / 2)
})

test('closes the front and cuts the roof away without freezing the picture', async () => {
  const card = await page.evaluate<string>(`(() => {
    const gl = document.createElement('canvas').getContext('webgl2')
    const names = gl?.getExtension('WEBGL_debug_renderer_info')
    return names ? String(gl.getParameter(names.UNMASKED_RENDERER_WEBGL)) : 'Basic Render'
  })()`)
  const slowest: number[] = []
  const front = page.getByRole('switch', { name: 'Front wall' })
  const floors = page.getByRole('group', { name: 'Show floors up to' })
  for (const change of [
    () => front.check(),
    () => front.uncheck(),
    () => floors.getByRole('button', { name: 'Floor 1' }).click(),
    () => floors.getByRole('button', { name: 'Roof' }).click(),
  ]) {
    const before = await freePicture()
    // Starts to measure first, so that the frame with the change in it is one of them.
    const measured = page.evaluate<number>(`new Promise((resolve) => {
      let slowest = 0
      let last = performance.now()
      const start = last
      const next = () => {
        const now = performance.now()
        slowest = Math.max(slowest, now - last)
        last = now
        if (now - start < 1200) requestAnimationFrame(next)
        else resolve(slowest)
      }
      requestAnimationFrame(next)
    })`)
    await change()
    slowest.push(Math.round(await measured))
    expect((await freePicture()).equals(before)).toBe(false)
  }
  test.info().annotations.push({
    type: 'slowest frames',
    description: `${slowest.join(', ')} ms on ${card}`,
  })
  if (!NO_CARD.test(card)) expect(Math.max(...slowest)).toBeLessThanOrEqual(100)
})

test('says nothing is wrong in the console', () => {
  expect(problems).toEqual([])
})

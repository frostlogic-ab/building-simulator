import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { _electron, expect, test, type ElectronApplication, type Page } from '@playwright/test'

const appFolder = join(import.meta.dirname, '..')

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
  if (!existsSync(join(appFolder, 'out/main/index.js'))) {
    throw new Error('The app is not built. Run `npm run build` first, or use `npm run e2e`.')
  }
  problems.length = 0
  const env = { ...process.env, BSIM_FORCE_WEBGL: '1' } as Record<string, string>
  delete env['ELECTRON_RENDERER_URL']
  delete env['ELECTRON_RUN_AS_NODE']
  app = await _electron.launch({ args: [appFolder], env })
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

/** The mean brightness from 0 to 255 of a part of the picture, given as shares of its size. */
async function brightness(left: number, top: number, right: number, bottom: number) {
  const image = (await page.locator('#stage').screenshot()).toString('base64')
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

/** The snow behind the building, and the inside of the room. */
const SNOW = [0.02, 0.45, 0.1, 0.7] as const
const ROOM = [0.3, 0.5, 0.6, 0.7] as const

const setTime = (hours: number) =>
  page.getByRole('slider', { name: 'Time of day' }).fill(String(hours * 60))

test('draws with WebGL when it is asked to', async () => {
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', 'WebGL 2')
})

test('has bright snow at noon, and a lit room in the dark at night', async () => {
  await setTime(12)
  await expect.poll(() => brightness(...SNOW), { timeout: 30_000 }).toBeGreaterThan(120)
  await setTime(22)
  await expect.poll(() => brightness(...SNOW), { timeout: 30_000 }).toBeLessThan(90)
  expect(await brightness(...ROOM)).toBeGreaterThan((await brightness(...SNOW)) + 20)
  await setTime(12)
})

test('fades the walls to glass and back without freezing the picture', async () => {
  const card = await page.evaluate<string>(`(() => {
    const gl = document.createElement('canvas').getContext('webgl2')
    const names = gl?.getExtension('WEBGL_debug_renderer_info')
    return names ? String(gl.getParameter(names.UNMASKED_RENDERER_WEBGL)) : 'Basic Render'
  })()`)
  const slowest: number[] = []
  for (const walls of ['Glass', 'Solid', 'Open front']) {
    const before = await page.locator('#stage').screenshot()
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
    await page.getByRole('radio', { name: walls }).check()
    slowest.push(Math.round(await measured))
    expect((await page.locator('#stage').screenshot()).equals(before)).toBe(false)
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

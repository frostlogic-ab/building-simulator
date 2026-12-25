import { cp, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { goToTime } from './core-clock'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')

let folder: string
let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  // The office from shortly before noon, so that the core does not have to work out the morning.
  folder = await mkdtemp(join(tmpdir(), 'bsim-exterior-'))
  await cp(OFFICE, folder, { recursive: true })
  const file = join(folder, 'building.json')
  const building = JSON.parse(await readFile(file, 'utf8')) as Record<string, unknown>
  await writeFile(file, JSON.stringify({ ...building, start: '2026-01-12T11:50:00' }))
  app = await launchApp({ BSIM_BUILDING: folder })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  page.on('console', (message) => {
    if (message.type() === 'error') problems.push(message.text())
  })
  // Once more, now that nothing that it says can be missed.
  await page.waitForLoadState()
  await page.evaluate('void setTimeout(() => location.reload())')
  await page.waitForEvent('load')
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  await app.close()
  await rm(folder, { recursive: true, force: true })
})

/** A part of the 3D view between the bars and the panel, as shares of its size. */
type Part = readonly [left: number, top: number, right: number, bottom: number]

/** The sky with the city before it. */
const SKY: Part = [0.3, 0.02, 0.7, 0.08]
const FRONT: Part = [0.2, 0.35, 0.8, 0.6]
/** The upper floor, behind the glass. */
const ROOMS: Part = [0.15, 0.4, 0.6, 0.48]

/** The pixels in a part of the 3D view. The bars and the panel lie on top of the rest. */
async function pixelsOf([left, top, right, bottom]: Part): Promise<number[]> {
  const clip = await page.evaluate<{
    x: number
    y: number
    width: number
    height: number
  }>(`(() => {
    const box = (selector) => document.querySelector(selector).getBoundingClientRect()
    const [x, y] = [box('nav').right, box('header').bottom]
    const [width, height] = [box('#right').left - x, box('footer').top - y]
    return {
      x: x + ${String(left)} * width,
      y: y + ${String(top)} * height,
      width: ${String(right - left)} * width,
      height: ${String(bottom - top)} * height,
    }
  })()`)
  const image = await page.screenshot({ clip })
  return app.evaluate(({ nativeImage }, data) => {
    const bitmap = nativeImage.createFromBuffer(Buffer.from(data, 'base64')).toBitmap()
    return [...bitmap].filter((_, i) => i % 4 < 3)
  }, image.toString('base64'))
}

/** From 0 to 255. */
const brightness = (pixels: readonly number[]) =>
  pixels.reduce((sum, value) => sum + value, 0) / pixels.length

/** How much the pixels differ from each other on average, from 0 to 255. */
const difference = (before: readonly number[], after: readonly number[]) =>
  brightness(before.map((value, i) => Math.abs(value - (after[i] ?? 0))))

test('closes the front with glass, and opens it again', async () => {
  const front = page.getByRole('switch', { name: 'Front wall' })
  await goToTime(page, '2026-01-12T12:00')
  await page.waitForTimeout(1500)
  await expect(front).not.toBeChecked()
  const open = await pixelsOf(FRONT)
  // Without this, the checks below could pass because of what moves in the picture.
  await page.waitForTimeout(700)
  const still = difference(open, await pixelsOf(FRONT))
  await front.check()
  await expect.poll(async () => difference(open, await pixelsOf(FRONT))).toBeGreaterThan(still + 8)
  await front.uncheck()
  await expect.poll(async () => difference(open, await pixelsOf(FRONT))).toBeLessThan(still + 4)
  test.info().annotations.push({ type: 'still', description: String(still) })
})

test('has the sky of the time of day', async () => {
  await page.getByRole('switch', { name: 'Front wall' }).check()
  const noon = { sky: brightness(await pixelsOf(SKY)), rooms: brightness(await pixelsOf(ROOMS)) }
  await page.screenshot({ path: test.info().outputPath('noon.png') })
  await goToTime(page, '2026-01-12T16:45')
  await expect
    .poll(async () => brightness(await pixelsOf(SKY)), { timeout: 30_000 })
    .toBeLessThan(noon.sky * 0.65)
  await page.screenshot({ path: test.info().outputPath('evening.png') })
  // The lamps keep the rooms bright when it gets dark.
  const evening = { sky: brightness(await pixelsOf(SKY)), rooms: brightness(await pixelsOf(ROOMS)) }
  expect(evening.rooms / noon.rooms).toBeGreaterThan(evening.sky / noon.sky + 0.1)
  test.info().annotations.push({ type: 'light', description: JSON.stringify({ noon, evening }) })
})

test('says nothing is wrong in the console', () => {
  expect(problems).toEqual([])
})

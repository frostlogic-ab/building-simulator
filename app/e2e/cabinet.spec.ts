import { cp, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { cpus, tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { goToTime } from './core-clock'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

// The core works out more than an hour of a whole store.
test.describe.configure({ mode: 'serial', timeout: 240_000 })

/** What draws when a computer, such as one that runs the tests on GitHub, has no graphics card. */
const NO_CARD = /SwiftShader|Basic Render|llvmpipe|Paravirtual/i

const SUPERMARKET = join(import.meta.dirname, '../../templates/supermarket')
const CABINET = 'mc-14'
const NAME = 'MC-14 Meat cabinet'
/** What minced meat may be, in °C. The alarm of the BMS has the same number. */
const LIMIT = 4

let folder: string
let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  // The store from shortly before noon, so that the core does not have to work out the morning.
  folder = await mkdtemp(join(tmpdir(), 'bsim-cabinet-'))
  await cp(SUPERMARKET, folder, { recursive: true })
  const file = join(folder, 'building.json')
  const building = JSON.parse(await readFile(file, 'utf8')) as Record<string, unknown>
  await writeFile(file, JSON.stringify({ ...building, start: '2026-01-12T11:58:00' }))
  app = await launchApp({ BSIM_BUILDING: folder })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  await goToTime(page, '2026-01-12T12:00')
})

test.afterAll(async () => {
  await app.close()
  await rm(folder, { recursive: true, force: true })
})

const panel = () => page.locator('#right')
const list = () => panel().locator('.cabinets')
const line = () => list().getByRole('button', { name: NAME })
const setting = (name: string) => panel().getByRole('switch', { name })
/** What the 3D view says about a cabinet. */
const seen = async (name = NAME) =>
  new RegExp(`${name}: .*?(?=\\. |\\.$)`).exec(
    (await page.locator('#equipment-in-3d').textContent()) ?? '',
  )?.[0]
const picture = (name: string) => page.screenshot({ path: test.info().outputPath(`${name}.png`) })

/** What the app draws in four seconds. */
const framesPerSecond = () =>
  page.evaluate<number>(`new Promise((resolve) => {
    const start = performance.now()
    let frames = 0
    const next = (now) => {
      frames += 1
      if (now - start < 4000) requestAnimationFrame(next)
      else resolve((frames * 1000) / (now - start))
    }
    requestAnimationFrame(next)
  })`)

/** What is true in the cabinet now, in °C. */
async function inside(what: 'air' | 'goods'): Promise<number> {
  return Number((await readFromCore(page, `${CABINET}/${what}`))?.true_value)
}

test('lists the cabinets, and goes to one', async () => {
  await expect(list().getByRole('heading')).toContainText('nearest to their limit first')
  await list()
    .getByRole('button', { name: /Show all \d+ cabinets/ })
    .click()
  await expect(list().locator('.list button')).toHaveCount(43)
  await expect(line()).toContainText(/Cooling, \d\.\d K left/)
  await line().click()
  await expect(panel().getByRole('heading', { name: NAME })).toBeVisible()
  await expect(panel()).toContainText('Goods may be')
  await expect(panel()).toContainText(`at most ${String(LIMIT)}.0 °C`)
  await expect
    .poll(() => seen())
    .toMatch(/lamp green, cooling, .*(doors closed|doors? open), clear glass/)
  await picture('running')
})

test('draws 30 frames per second or more with forty cabinets in view', async () => {
  const card = await page.evaluate<string>(`(() => {
    const gl = document.createElement('canvas').getContext('webgl2')
    const names = gl?.getExtension('WEBGL_debug_renderer_info')
    return names ? String(gl.getParameter(names.UNMASKED_RENDERER_WEBGL)) : 'Basic Render'
  })()`)
  const look = page.locator('.look-at')
  await look.getByRole('button', { name: 'Cold aisle', exact: true }).dispatchEvent('click')
  const computer = `${card}, ${cpus()[0]?.model.trim() ?? ''}`
  const flows = page.locator('#flows-in-3d')
  // In a store that runs, the air, the fans and the doors move, and the core has news all the time.
  for (const [when, mode] of [
    ['while time stands still', { type: 'paused' }],
    ['at 60×', { type: 'fast', speed: 60 }],
  ] as const) {
    await sendToCore(page, { type: 'set-mode', mode })
    const still = expect(flows)
    await (mode.type === 'paused' ? still : still.not).toContainText('Time stands still')
    await page.waitForTimeout(4000)
    const rate = await framesPerSecond()
    const description = `${rate.toFixed(0)} frames per second ${when} on ${computer}`
    test.info().annotations.push({ type: 'frame rate', description })
    console.log(description)
    await picture(`forty-cabinets-${mode.type}`)
    if (!NO_CARD.test(card)) expect(rate, when).toBeGreaterThanOrEqual(30)
  }
  await sendToCore(page, { type: 'set-mode', mode: { type: 'paused' } })

  await look.getByRole('button', { name: NAME, exact: true }).dispatchEvent('click')
  await expect(panel().getByRole('heading', { name: NAME })).toBeVisible()
})

test('switches the cabinet off, and sees the air warm before the goods', async () => {
  const before = { air: await inside('air'), goods: await inside('goods') }
  await setting('Cooling on').click()
  await expect(panel().locator('.status')).toHaveText('Off')
  await expect(page.getByText('Refrigeration is off.')).toBeVisible()
  await expect.poll(() => seen()).toContain('lamp amber, off')

  await goToTime(page, '2026-01-12T12:30')
  const after = { air: await inside('air'), goods: await inside('goods') }
  expect(after.air - before.air).toBeGreaterThan(3)
  expect(after.goods - before.goods).toBeLessThan(1)
  expect(after.goods).toBeLessThan(LIMIT)
  // The goods get warmer all the same, and the panel tells for how long they last.
  await expect(panel()).toContainText(/Time until then\d+ (h|min)[^.]* at this rate/)
  await expect(panel().locator('.trend-box').first()).toContainText('GoodsAir')
  await picture('air-is-warm')
})

test('finds the alarm of the BMS when the goods are too warm', async () => {
  // Doors that stand open let the warm air of the store in, and it goes faster.
  await setting('Doors held open').click()
  let minutes = 40
  while ((await inside('goods')) < LIMIT + 0.3 && minutes < 180) {
    const time = `${String(12 + Math.floor(minutes / 60))}:${String(minutes % 60).padStart(2, '0')}`
    await goToTime(page, `2026-01-12T${time}`)
    minutes += 10
  }
  await expect(panel().locator('.status')).toHaveText('Off, goods too warm')
  await expect.poll(() => seen()).toMatch(/lamp red, too warm, .*marked as too warm, \d doors open/)
  await picture('too-warm')

  await page.getByRole('button', { name: /^BMS/ }).click()
  const bms = page.getByRole('region', { name: 'Building management system' })
  await bms.getByRole('tab', { name: 'Alarms' }).click()
  const alarm = bms.getByRole('listitem').filter({ hasText: `${NAME}: the goods are too warm` })
  await expect(alarm).toContainText('still active', { timeout: 30_000 })
  await picture('alarm')
})

test('starts a defrost, which melts the frost on the coil', async () => {
  await page.getByRole('button', { name: 'Building', exact: true }).click()
  const name = 'FC-1 Freezer cabinet'
  await page.locator('.look-at').getByRole('button', { name, exact: true }).dispatchEvent('click')
  await expect(panel().getByRole('heading', { name })).toBeVisible()
  await expect.poll(() => seen(name)).toContain('lamp green, cooling')
  await panel().getByRole('button', { name: 'Defrost now' }).click()
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 10 } })
  await expect(panel().locator('.status')).toHaveText('Defrosting', { timeout: 30_000 })
  await expect.poll(() => seen(name)).toContain('lamp blue, defrosting')
  await expect.poll(() => seen(name), { timeout: 90_000 }).toContain('water runs from the coil')
  await picture('defrost')
  expect(problems).toEqual([])
})

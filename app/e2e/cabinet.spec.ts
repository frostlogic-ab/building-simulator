import { cp, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { goToTime } from './core-clock'
import { readFromCore } from './core-commands'
import { launchApp } from './launch'

// The core works out more than an hour of a whole store.
test.describe.configure({ mode: 'serial', timeout: 180_000 })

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
/** What the 3D view says about the cabinet. */
const seen = async () =>
  new RegExp(`${NAME}:[^.]*`).exec(
    (await page.locator('#equipment-in-3d').textContent()) ?? '',
  )?.[0]
const picture = (name: string) => page.screenshot({ path: test.info().outputPath(`${name}.png`) })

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
  await expect.poll(seen).toMatch(/lamp green, cooling, .*(doors closed|doors? open), clear glass/)
  await picture('running')
})

test('switches the cabinet off, and sees the air warm before the goods', async () => {
  const before = { air: await inside('air'), goods: await inside('goods') }
  await setting('Cooling on').click()
  await expect(panel().locator('.status')).toHaveText('Off')
  await expect(page.getByText('Refrigeration is off.')).toBeVisible()
  await expect.poll(seen).toContain('lamp amber, off')

  await goToTime(page, '2026-01-12T12:20')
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
  await expect.poll(seen).toMatch(/\d doors open/)
  let minutes = 30
  while ((await inside('goods')) < LIMIT + 0.3 && minutes < 180) {
    const time = `${String(12 + Math.floor(minutes / 60))}:${String(minutes % 60).padStart(2, '0')}`
    await goToTime(page, `2026-01-12T${time}`)
    minutes += 10
  }
  await expect(panel().locator('.status')).toHaveText('Off, goods too warm')
  await expect.poll(seen).toMatch(/lamp red, too warm, .*marked as too warm/)
  await picture('too-warm')

  await page.getByRole('button', { name: /^BMS/ }).click()
  const bms = page.getByRole('region', { name: 'Building management system' })
  await bms.getByRole('tab', { name: 'Alarms' }).click()
  const alarm = bms.getByRole('listitem').filter({ hasText: NAME })
  await expect(alarm).toContainText('the goods are too warm', { timeout: 30_000 })
  await picture('alarm')
  expect(problems).toEqual([])
})

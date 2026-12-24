import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { sendToCore } from './core-commands'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  app = await launchApp()
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  // Ten minutes, which a change of the weather takes, are then a second.
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 600 } })
})

test.afterAll(async () => {
  await app.close()
})

const panel = () => page.getByRole('complementary', { name: 'Details' })
const choice = (name: 'Real weather' | 'By hand') =>
  panel().getByRole('group', { name: 'Weather' }).getByRole('button', { name })
const startDate = () => panel().getByLabel('Start date')
const slider = () => panel().getByRole('slider', { name: 'Outdoor temperature' })
const credit = () => panel().locator('.credit')
const outdoors = async () => {
  const text = await panel().locator('.big dd').nth(1).textContent()
  return Number(text?.replace('−', '-').replace(' °C', ''))
}

test('starts with the weather by hand', async () => {
  await expect(choice('By hand')).toHaveAttribute('aria-pressed', 'true')
  await expect(startDate()).toHaveCount(0)
  await expect(credit()).toBeHidden()
  expect(await outdoors()).toBe(-10)
})

test('follows real weather from the day that is chosen, and credits it', async () => {
  await choice('Real weather').click()
  await expect(choice('Real weather')).toHaveAttribute('aria-pressed', 'true')
  await expect(startDate()).toHaveValue('2019-01-12')
  await expect(credit()).toContainText('Weather data from SMHI, CC BY 4.0 SE')

  await startDate().fill('2019-07-26')
  await startDate().blur()
  // The coldest hour of that day is at 19.8 °C.
  await expect.poll(outdoors, { timeout: 20_000 }).toBeGreaterThan(15)
  await expect(startDate()).toHaveValue('2019-07-26')
  await page.screenshot({ path: test.info().outputPath('real-weather.png') })
})

test('keeps a temperature that is set by hand until it is let go', async () => {
  await slider().focus()
  await page.keyboard.press('Home')
  await expect(choice('By hand')).toHaveAttribute('aria-pressed', 'true')
  await expect(slider()).toHaveValue('-25')
  await expect.poll(outdoors, { timeout: 20_000 }).toBe(-25)
  // Another date is no reason to let go.
  await startDate().fill('2019-07-27')
  await startDate().blur()
  await expect(page.locator('.message')).toContainText('stays where you set it')
  await expect(panel().locator('.activity')).toContainText('from 27 Jul 2019')
  await expect(choice('By hand')).toHaveAttribute('aria-pressed', 'true')
  await expect(slider()).toHaveValue('-25')
  expect(await outdoors()).toBe(-25)
  await page.screenshot({ path: test.info().outputPath('by-hand.png') })

  await choice('Real weather').click()
  await expect(choice('Real weather')).toHaveAttribute('aria-pressed', 'true')
  await expect.poll(outdoors, { timeout: 20_000 }).toBeGreaterThan(5)
  await expect(panel().locator('.activity')).toContainText('real weather again')
  await expect(startDate()).toHaveValue('2019-07-27')
})

test('undoes the choice', async () => {
  const undo = page.getByRole('button', { name: 'Undo' })
  for (let i = 0; i < 5; i += 1) {
    await undo.click()
    await expect(page.locator('.message')).toContainText('Undone')
  }
  await expect(choice('By hand')).toHaveAttribute('aria-pressed', 'true')
  await expect(startDate()).toHaveCount(0)
  await expect.poll(outdoors, { timeout: 20_000 }).toBe(-10)
  expect(problems).toEqual([])
})

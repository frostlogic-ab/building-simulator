import { join } from 'node:path'
import { readFileSync } from 'node:fs'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { State, Tours } from '../src/shared/api'
import { goToTime } from './core-clock'
import { readFromCore, stateOfCore } from './core-commands'
import { launchApp } from './launch'

// One app for all, because the office takes a while to open. The tour of the building alone takes
// more than a minute and a half.
test.describe.configure({ mode: 'serial', timeout: 240_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')
const TOURS = JSON.parse(readFileSync(join(OFFICE, 'tours.json'), 'utf8')) as Tours
/** What the tour of the building does to it, and at which stop. */
const HEAT = { stop: 3, point: 'substation-1/district-valve' } as const
const POWER = { stop: 6, point: 'main-board-1/breaker-3' } as const

let app: ElectronApplication
let page: Page
let before: State
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(180_000)
  app = await launchApp({ BSIM_BUILDING: OFFICE })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  await goToTime(page, '2026-01-12T00:20')
  before = await stateOfCore(page)
})

test.afterAll(async () => {
  await app.close()
})

const panel = () => page.locator('#right')
const tour = () => page.locator('#tour')
const button = (name: string) => page.getByRole('button', { name, exact: true })
const stops = () => page.locator('.tour-stops button')
const picture = (name: string) => page.screenshot({ path: test.info().outputPath(`${name}.png`) })
const isOn = async (point: `${string}/${string}`) =>
  (await readFromCore(page, point))?.true_value === true
/** Waits until the tour has shut or opened it. Asking takes seconds while time runs fast. */
const becomesOff = (point: `${string}/${string}`) =>
  expect.poll(() => isOn(point), { timeout: 14_000 }).toBe(false)

/** What the page shows of the view that the user has chosen. */
const shownView = () =>
  page.evaluate(`[...document.querySelectorAll('#left [aria-pressed="true"], #left :checked')]
    .map((it) => it.getAttribute('aria-label') ?? it.textContent).join('\\n')`)

/** Waits until the tour of the building is at this stop, counted from 1. */
async function stopIs(number: number): Promise<void> {
  await expect(tour()).toHaveAttribute('data-stop', String(number), { timeout: 60_000 })
  await expect(stops().nth(number - 1)).toHaveAttribute('aria-pressed', 'true')
}

/** In how many places the brackets around the equipment are, before `act` and in each frame after it. */
async function placesAfter(act: string): Promise<number> {
  return page.evaluate<number>(`(async () => {
    const lines = document.querySelector('#brackets .selected')
    const places = new Set([lines.getAttribute('d')])
    ;${act}
    const end = performance.now() + 2500
    while (performance.now() < end) {
      await new Promise(requestAnimationFrame)
      places.add(lines.getAttribute('d'))
    }
    return places.size
  })()`)
}

test('plays the tour of the chiller to the end, and changes nothing', async () => {
  await page
    .locator('.look-at')
    .getByRole('button', { name: 'Chiller', exact: true })
    .dispatchEvent('click')
  await panel().getByRole('tab', { name: 'How it works' }).click()
  await expect(stops()).toHaveCount(4)
  // The numbers are those of the building.
  const { points } = await stateOfCore(page)
  const pressure = points['chiller-1/condensing-pressure']?.true_value as number
  await expect(stops().nth(1)).toContainText(`${pressure.toFixed(1)}`)
  await expect(panel()).toContainText('the least accurate part of the simulation')
  const sensors = page.locator('#sensor-labels > :not([hidden])')
  await expect(sensors.first()).toBeVisible()

  await button('Play the tour').click()
  for (let at = 0; at < 4; at += 1) {
    await expect(stops().nth(at)).toHaveAttribute('aria-pressed', 'true', { timeout: 30_000 })
    await expect(panel().locator('.tour-stops [aria-pressed="true"]')).toHaveCount(1)
    await expect(button('Pause the tour')).toBeVisible()
    // The text beside the picture has the values now.
    await expect(sensors).toHaveCount(0)
    if (at === 0) await picture('chiller')
  }
  await expect(button('Play the tour')).toBeVisible({ timeout: 30_000 })
  await expect(panel().locator('.tour-stops [aria-pressed="true"]')).toHaveCount(0)
  await expect(sensors.first()).toBeVisible()
  expect(await stateOfCore(page)).toEqual(before)
})

test('goes back and on by hand, and waits while it is paused', async () => {
  await button('Next').click()
  await expect(stops().first()).toHaveAttribute('aria-pressed', 'true')
  await expect(button('Back')).toBeDisabled()
  await button('Next').click()
  await expect(stops().nth(1)).toHaveAttribute('aria-pressed', 'true')
  await button('Back').click()
  await expect(stops().first()).toHaveAttribute('aria-pressed', 'true')
  await stops().nth(3).click()
  await button('Go on').click()
  await button('Pause the tour').click()
  await expect(stops().nth(3)).toHaveAttribute('aria-pressed', 'true')
  await button('End the tour').click()
  await expect(button('Play the tour')).toBeVisible()

  // Another tab ends it, and the camera has all of the chiller again.
  await stops().nth(2).click()
  await panel().getByRole('tab', { name: 'Live' }).click()
  await expect(page.locator('#sensor-labels > :not([hidden])').first()).toBeVisible()
  await panel().getByRole('tab', { name: 'How it works' }).click()
  await expect(button('Play the tour')).toBeVisible()
})

test('cuts from stop to stop when the user wants less motion', async () => {
  const click = (at: number) =>
    `document.querySelectorAll('.tour-stops button')[${String(at)}].click()`
  await stops().first().click()
  await page.waitForTimeout(3000)
  expect(await placesAfter(click(3))).toBeGreaterThan(5)
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.waitForTimeout(1000)
  // Where it was, and where it is.
  expect(await placesAfter(click(0))).toBe(2)
  await page.emulateMedia({ reducedMotion: null })
  await panel().getByRole('button', { name: 'Close and show the whole building' }).click()
})

test('plays the tour of the building to the end, and puts the building back', async () => {
  const names = TOURS.building?.stops.map(({ title }) => title) ?? []
  const view = await shownView()
  await panel().getByRole('button', { name: 'Play the tour' }).click()
  await expect(stops()).toHaveCount(names.length)
  await expect(panel()).toBeHidden()
  for (const [at, name] of names.entries()) {
    await stopIs(at + 1)
    await expect(stops().nth(at)).toContainText(name)
    if (at + 1 === HEAT.stop) {
      await becomesOff(HEAT.point)
      await expect(stops().nth(at)).toContainText(/−\d+ °C/)
    }
    if (at + 1 === POWER.stop) {
      // Each stop begins in the building as it was.
      expect(await isOn(HEAT.point)).toBe(true)
      await becomesOff(POWER.point)
    }
    await picture(`building-${String(at + 1)}`)
  }
  await expect(tour()).toBeHidden({ timeout: 60_000 })
  await expect(page.locator('.message')).toContainText('The building is as it was before')
  expect(await stateOfCore(page)).toEqual(before)
  expect(await shownView()).toBe(view)
  await expect(page.locator('.clock time')).toHaveAttribute('datetime', before.time)
})

test('stops the tour of the building halfway, and finds nothing changed', async () => {
  const view = await shownView()
  await panel().getByRole('button', { name: 'Play the tour' }).click()
  await stopIs(1)
  await page.keyboard.press('ArrowRight')
  await stopIs(2)
  await button('Next').click()
  await stopIs(HEAT.stop)
  // While the heating is shut and an hour or so has passed.
  await becomesOff(HEAT.point)
  await expect
    .poll(async () => (await stateOfCore(page)).seconds - before.seconds)
    .toBeGreaterThan(60)
  // Paused, the building stands still too.
  await page.keyboard.press('Space')
  await expect(tour()).toHaveAttribute('data-state', 'paused')
  await expect.poll(async () => (await stateOfCore(page)).mode.type).toBe('paused')
  // Nothing behind the tour can be used in the meantime.
  await page.keyboard.press('Control+z')
  expect(await isOn(HEAT.point)).toBe(false)

  await page.keyboard.press('Escape')
  await expect(tour()).toBeHidden({ timeout: 60_000 })
  await expect(panel()).toBeVisible()
  expect(await stateOfCore(page)).toEqual(before)
  expect(await shownView()).toBe(view)
})

test('shows in the tour of the BMS that a machine without power raises an alarm', async () => {
  const count = page.locator('#top .count')
  await page.getByRole('group', { name: 'Screen' }).getByRole('button', { name: 'BMS' }).click()
  await page.locator('#bms').getByRole('button', { name: 'Play the tour' }).click()
  await stopIs(1)
  await expect(page.locator('#bms')).toBeHidden()
  await expect(stops()).toHaveCount(TOURS.bms?.stops.length ?? 0)
  await expect(count).toHaveCount(0)
  await stops().nth(4).click()
  await expect(count).toBeVisible({ timeout: 14_000 })
  await picture('bms')
  await button('End the tour').first().click()
  await expect(page.locator('#bms')).toBeVisible({ timeout: 60_000 })
  await expect(count).toHaveCount(0)
  expect(await stateOfCore(page)).toEqual(before)
})

test('has no errors on the page', () => {
  expect(problems).toEqual([])
})

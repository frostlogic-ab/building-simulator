import { mkdtempSync, readdirSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { Command } from '../src/shared/api'
import { goToTime } from './core-clock'
import { sendToCore } from './core-commands'
import { launchApp } from './launch'

// One recording for all. Each test goes on where the one before it has stopped. Drawing takes a
// while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

let app: ElectronApplication
let page: Page
/** Where the recordings of the user are, for this test alone. */
let userFolder: string
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  userFolder = mkdtempSync(join(tmpdir(), 'bsim-replay-'))
  app = await launchApp({ BSIM_USER_FOLDER: userFolder })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  // Only the test decides, and the time stands still.
  await page.evaluate(`window.buildingSimulator.stopBms()`)
  await goToTime(page, '2026-01-12T12:00')
})

test.afterAll(async () => {
  await app.close()
  rmSync(userFolder, { recursive: true, force: true, maxRetries: 5 })
})

const button = (name: string) => page.getByRole('button', { name, exact: true })
const panel = () => page.getByRole('complementary', { name: 'Details' })
const inPicture = () => page.locator('#equipment-in-3d')
const banner = () => page.locator('.replay-banner')
const timeline = () => page.getByRole('slider', { name: 'Time in the recording' })
const lookAt = (name: string) => page.locator('.look-at').getByRole('button', { name, exact: true })
const heating = () => panel().getByRole('switch', { name: 'Heating water', exact: true })

/** The simulated time that the app shows, in seconds. */
const shownTime = async () =>
  Date.parse(`${(await page.locator('.clock time').getAttribute('datetime')) ?? ''}Z`) / 1000

/** Lets at least `seconds` of simulated time pass, and stops the time again. */
async function letPass(seconds: number, speed = '600×'): Promise<number> {
  const from = await shownTime()
  await button(speed).click()
  await expect.poll(shownTime, { intervals: [50] }).toBeGreaterThanOrEqual(from + seconds)
  await button('Pause').click()
  await expect(button('Pause')).toHaveAttribute('aria-pressed', 'true')
  return shownTime()
}

/** Goes to `at` on the timeline, in seconds of the simulated clock. */
async function jumpTo(at: number): Promise<void> {
  const start = Number(await timeline().getAttribute('min'))
  await timeline().evaluate(
    (input, value) => {
      const slider = input as unknown as { value: string; dispatchEvent(event: Event): void }
      slider.value = String(value)
      slider.dispatchEvent(new Event('input', { bubbles: true }))
    },
    start + at - recordedFrom,
  )
  // There is a sample at each full second, and one at the beginning.
  await expect.poll(shownTime).toBe(Math.max(Math.floor(at), recordedFrom))
}

let recordedFrom = 0
/** When the heater came, and when the heating water was shut off. */
let added = 0
/** When the heater came back, after it was taken away for a few seconds. */
let returned = 0
let shut = 0

test('records a run in which equipment is changed', async () => {
  await expect(inPicture()).toContainText('Heating shut-off valve: valve open')
  await expect(inPicture()).not.toContainText('Electric heater')
  await expect(button('Pause')).toHaveAttribute('aria-pressed', 'true')
  await button('Record').click()
  const stop = button('Stop recording')
  await expect(stop).toContainText('0:00:00')
  recordedFrom = await shownTime()
  await expect(stop).toContainText(/\d kB/)

  added = await letPass(300)
  const heater: Command = {
    type: 'add',
    equipment: {
      id: 'electric-heater-1',
      name: 'Electric heater',
      type: 'electric-heater',
      room: 'room-1',
      position: { x_m: 2, y_m: 2, z_m: 0 },
      rotation_deg: 0,
    },
    connections: [],
  }
  await sendToCore(page, heater)
  await expect(inPicture()).toContainText('Electric heater')

  await letPass(300)
  await lookAt('Electric heater').click()
  await panel().getByRole('button', { name: 'Remove from the building' }).click()
  await expect(inPicture()).not.toContainText('Electric heater')
  returned = await letPass(3, '1×')
  await button('Undo').click()
  await expect(inPicture()).toContainText('Electric heater')

  shut = await letPass(300)
  await lookAt('Whole building').click()
  await heating().click()
  await expect(inPicture()).toContainText('Heating shut-off valve: valve closed')
  await letPass(300)
  await expect(stop).toContainText(/0:(1[5-9]|[2-5]\d):\d\d/)

  await stop.click()
  await expect(page.locator('.message')).toContainText('The recording is saved.')
  await expect(button('Record')).toBeVisible()
  expect(readdirSync(join(userFolder, 'recordings'))).toEqual([
    expect.stringMatching(/ 1\.bsimrun$/),
  ])
})

test('plays it from the list, and says clearly that it is a recording', async () => {
  await button('Recordings').click()
  const list = page.getByRole('region', { name: 'Recordings' })
  const began = `Mon 12 Jan, ${new Date(recordedFrom * 1000).toISOString().slice(11, 16)}`
  await expect(list).toContainText(began)
  await expect(list).toContainText(join(userFolder, 'recordings'))
  await list.getByRole('button', { name: /^Play / }).click()
  await expect(list).toBeHidden()
  await expect(banner()).toContainText('Recording')
  await expect(banner()).toContainText(began)
  await expect(inPicture()).not.toContainText('Electric heater')
  await expect(inPicture()).toContainText('Heating shut-off valve: valve open')
})

test('has each change at its time, whatever was shown before', async () => {
  await button('Pause').click()
  for (const at of [shut, added, recordedFrom, shut, recordedFrom]) {
    // The change was made while the time stood still there, so the next second is the first with it.
    await jumpTo(at - 1)
    await expect(inPicture()).toContainText('valve open')
    if (at <= added) await expect(inPicture()).not.toContainText('Electric heater')
    else await expect(inPicture()).toContainText('Electric heater')
    if (at === recordedFrom) continue
    await jumpTo(at + 1)
    await expect(inPicture()).toContainText('Electric heater')
    await expect(inPicture()).toContainText(`valve ${at === shut ? 'closed' : 'open'}`)
  }
})

test('has equipment that came back as it was before', async () => {
  await jumpTo(returned - 1)
  await expect(inPicture()).not.toContainText('Electric heater')
  await jumpTo(returned + 1)
  await expect(inPicture()).toContainText('Electric heater')
  await lookAt('Electric heater').click()
  const isOn = panel().getByRole('switch', { name: 'Switched on', exact: true })
  await expect(isOn).toBeChecked()
  await expect(panel().getByRole('slider', { name: 'Setpoint', exact: true })).toBeVisible()
})

test('shows a change when it plays up to it', async () => {
  await jumpTo(added - 30)
  await expect(inPicture()).not.toContainText('Electric heater')
  await button('60×').click()
  await expect(inPicture()).toContainText('Electric heater')
  expect(await shownTime()).toBeGreaterThanOrEqual(added)
  await button('Pause').click()
  const stopped = await shownTime()
  await page.waitForTimeout(500)
  expect(await shownTime()).toBe(stopped)
})

test('lets nobody change the building meanwhile', async () => {
  await expect(button('Undo')).toBeDisabled()
  await expect(button('Add equipment')).toBeDisabled()
  await expect(button('BMS')).toBeDisabled()
  await expect(button('Record')).toBeHidden()
  await lookAt('Whole building').click()
  await expect(heating()).toBeDisabled()
  await lookAt('Electric heater').click()
  await expect(panel().getByRole('button', { name: 'Remove from the building' })).toBeDisabled()
  await page.keyboard.press('Delete')
  await expect(inPicture()).toContainText('Electric heater')
})

for (const width of [860, 1280]) {
  test(`fits in a window that is ${String(width)} wide`, async () => {
    await app.evaluate(({ BrowserWindow }, wanted) => {
      BrowserWindow.getAllWindows()[0]?.setSize(wanted, 700)
    }, width)
    await expect.poll(() => page.evaluate('innerWidth')).toBeLessThanOrEqual(width)
    const outside =
      await page.evaluate(`[...document.querySelectorAll('footer *, .replay-banner *')]
      .filter((it) => it.checkVisibility() && it instanceof HTMLElement)
      .filter((it) => getComputedStyle(it).display !== 'inline')
      .filter((it) => it.getBoundingClientRect().right > innerWidth || it.scrollWidth > it.clientWidth + 1)
      .map((it) => it.outerHTML)`)
    expect(outside).toEqual([])
    const [bar, details] = [await banner().boundingBox(), await panel().boundingBox()]
    expect((bar?.x ?? 0) + (bar?.width ?? 0)).toBeLessThanOrEqual(details?.x ?? 0)
  })
}

test('goes back to the building as it was left', async () => {
  await button('Back to the building').click()
  await expect(banner()).toBeEmpty()
  await expect(timeline()).toBeHidden()
  await expect(inPicture()).toContainText('Heating shut-off valve: valve closed')
  await expect(button('Pause')).toHaveAttribute('aria-pressed', 'true')
  await lookAt('Whole building').click()
  await expect(heating()).toBeEnabled()
  expect(problems).toEqual([])
})

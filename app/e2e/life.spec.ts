import { cpus } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { Command } from '../src/shared/api'
import { goToTime } from './core-clock'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

/** What draws when a computer, such as one that runs the tests on GitHub, has no graphics card. */
const NO_CARD = /SwiftShader|Basic Render|llvmpipe|Paravirtual/i

// One app for all, because the clock of the building only goes forward. Another program can slow down
// the picture for a moment, but not in three starts in a row.
test.describe.configure({ mode: 'serial', timeout: 240_000, retries: 2 })

const OFFICE = join(import.meta.dirname, '../../templates/office')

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

/** How many people are in the picture, in words. */
const people = () => page.locator('#people-in-3d')
const choose = (room: string) =>
  page.locator('#stage-panel').getByRole('button', { name: room, exact: true }).click()

/** Keeps a picture of the building with the report of the test. */
async function keepPicture(name: string): Promise<void> {
  // The camera flies there, and the light settles.
  await page.waitForTimeout(2500)
  const body = await page.screenshot()
  await test.info().attach(name, { body, contentType: 'image/png' })
}

test('is empty at night', async () => {
  await goToTime(page, '2026-01-12T03:00')
  await expect(people()).toHaveText('Nobody is in the building.')
  await keepPicture('night')
})

test('has everyone at work in the morning, and nobody in the restaurant yet', async () => {
  await goToTime(page, '2026-01-12T09:00')
  await expect(people()).toContainText('Open office 2: 8 people.')
  await expect(people()).toContainText('Kitchen: 2 people.')
  await expect(people()).not.toContainText('Restaurant')
  await keepPicture('morning')
})

test('has a full restaurant at lunch, with as many people as the core has calculated', async () => {
  await goToTime(page, '2026-01-12T12:00')
  const planned = await readFromCore(page, 'restaurant/people')
  expect(planned?.true_value).toBe(12)
  await expect(people()).toContainText('Restaurant: 12 people.')
  await choose('Restaurant')
  await keepPicture('restaurant')
  // Whoever is sent there comes into the picture, once the core has reckoned with them.
  await sendToCore(page, {
    type: 'change-physically',
    point: 'restaurant/people',
    value: 24,
  })
  await expect(people()).toContainText('Restaurant: 24 people.')
  await page.keyboard.press('Escape')
})

/** 72 people in all, as in the acceptance of the slice. */
const SEVENTY_TWO: Readonly<Record<string, number>> = {
  reception: 5,
  restaurant: 16,
  kitchen: 3,
  'open-office-2': 12,
  'meeting-room': 8,
  'quiet-room': 3,
  'open-office-3': 13,
  boardroom: 7,
  'project-studio': 5,
}

test('draws 30 frames per second or more with 72 people', async () => {
  const commands = Object.entries(SEVENTY_TWO).map(([room, value]): Command => ({
    type: 'change-physically',
    point: `${room}/people`,
    value,
  }))
  await sendToCore(page, ...commands, { type: 'set-mode', mode: { type: 'live' } })
  await expect(people()).toContainText('Restaurant: 16 people.')
  const all = (await people().textContent()) ?? ''
  const total = [...all.matchAll(/: (\d+) /g)].reduce((sum, [, count]) => sum + Number(count), 0)
  expect(total).toBe(72)
  await page.waitForTimeout(3000)

  const measure = () =>
    page.evaluate<{ rate: number; width: number; height: number }>(`new Promise((resolve) => {
      const start = performance.now()
      let frames = 0
      const next = (now) => {
        frames += 1
        if (now - start < 5000) requestAnimationFrame(next)
        else {
          const { width, height } = document.querySelector('#stage')
          resolve({ rate: (frames * 1000) / (now - start), width, height })
        }
      }
      requestAnimationFrame(next)
    })`)
  const card = await page.evaluate<string>(`(() => {
    const gl = document.createElement('canvas').getContext('webgl2')
    const names = gl?.getExtension('WEBGL_debug_renderer_info')
    return names ? String(gl.getParameter(names.UNMASKED_RENDERER_WEBGL)) : 'Basic Render'
  })()`)
  const renderer = await page.locator('#stage').getAttribute('data-renderer')
  const views = [
    ['the whole building', () => Promise.resolve()],
    ['open office 2', () => choose('Open office 2')],
  ] as const
  for (const [what, look] of views) {
    await look()
    await page.waitForTimeout(2500)
    const { rate, width, height } = await measure()
    test.info().annotations.push({
      type: 'frame rate',
      description:
        `${rate.toFixed(0)} frames per second with 72 people and ${what} in view, at ` +
        `${String(width)} x ${String(height)} pixels with ${renderer ?? ''} on ${card}, ` +
        (cpus()[0]?.model.trim() ?? ''),
    })
    await keepPicture(what)
    if (!NO_CARD.test(card)) expect(rate).toBeGreaterThanOrEqual(30)
  }
  await page.keyboard.press('Escape')
})

test('goes dark in the kitchen without electricity, and the people stay', async () => {
  await choose('Kitchen')
  await keepPicture('kitchen with power')
  await sendToCore(page, {
    type: 'change-physically',
    point: 'main-board-1/main-breaker',
    value: false,
  })
  await expect(page.locator('#equipment-in-3d')).toContainText('no power')
  await expect(people()).toContainText('Kitchen: 3 people.')
  await keepPicture('kitchen without power')
})

test('has no errors', () => {
  expect(problems).toEqual([])
})

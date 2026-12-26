import { cpSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { Command } from '../src/shared/api'
import { goToTime } from './core-clock'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped. Drawing takes a while
// on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 180_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')
const NAME = 'Supply air damper, meeting room'
const DAMPER = 'supply-damper-2'
/** What the 3D view calls the air in the damper, and in the duct after it. */
const STREAMS = ['supply damper 2 damper', 'supply air meeting room terminal'] as const

let app: ElectronApplication
let page: Page
/** A copy without a BMS, so that only the tests decide when a room is in use. */
let building: string
const problems: string[] = []

const RUN: Command = { type: 'set-mode', mode: { type: 'fast', speed: 60 } }
const people = (value: number): Command => ({
  type: 'change-physically',
  point: 'meeting-room/people',
  value,
})

test.beforeAll(async () => {
  test.setTimeout(150_000)
  building = join(mkdtempSync(join(tmpdir(), 'bsim-vav-')), 'office')
  cpSync(OFFICE, building, { recursive: true, filter: (path) => path !== join(OFFICE, 'bms') })
  app = await launchApp({ BSIM_BUILDING: building })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  await sendToCore(page, people(0))
  await goToTime(page, '2026-01-12T09:00')
})

test.afterAll(async () => {
  await app.close()
  rmSync(join(building, '..'), { recursive: true, force: true, maxRetries: 5 })
})

const panel = () => page.getByRole('complementary', { name: 'Details' })

async function ofCore(point: string): Promise<number> {
  return Number((await readFromCore(page, point))?.true_value)
}

/** How far open the blade of the damper stands in the 3D view, in %. */
async function drawnOpen(): Promise<number> {
  const text = await page.locator('#equipment-in-3d').innerText()
  const [, percent] = new RegExp(`${NAME}: damper (\\d+) % open`).exec(text) ?? []
  if (percent === undefined) throw new Error(`"${NAME}" is not in "${text}"`)
  return Number(percent)
}

/** How fast the air of a stream moves in the 3D view, in m/s. */
async function drawnSpeed(stream: string): Promise<number> {
  const text = await page.locator('#flows-in-3d').innerText()
  const [, moves, speed] =
    new RegExp(`${stream}: air at \\S+ °C, (moving at (\\S+) m/s|standing still)`).exec(text) ?? []
  if (moves === undefined) throw new Error(`"${stream}" is not in "${text}"`)
  return Number(speed ?? 0)
}

test('opens the damper, and lets more air through, when people fill the room', async () => {
  await page.locator('.look-at').getByRole('button', { name: NAME, exact: true }).click()
  await expect(panel()).toContainText('Meeting room')
  await sendToCore(page, RUN)
  for (const stream of STREAMS) {
    await expect.poll(() => drawnSpeed(stream), { timeout: 60_000 }).toBeGreaterThan(1)
  }
  // It has found its place for a room without people.
  await expect
    .poll(async () => Math.abs((await drawnOpen()) - (await ofCore(`${DAMPER}/damper`))))
    .toBeLessThan(2)
  const open = await drawnOpen()
  const speeds = await Promise.all(STREAMS.map(drawnSpeed))
  const co2 = await ofCore(`${DAMPER}/co2`)

  await sendToCore(page, people(20))
  await expect.poll(() => ofCore(`${DAMPER}/co2`), { timeout: 90_000 }).toBeGreaterThan(co2 + 100)
  await expect.poll(drawnOpen, { timeout: 90_000 }).toBeGreaterThan(open + 5)
  for (const [i, stream] of STREAMS.entries()) {
    await expect
      .poll(() => drawnSpeed(stream), { timeout: 90_000 })
      .toBeGreaterThan((speeds[i] ?? 0) * 1.25)
  }
})

test('says how it works, with the values of the room', async () => {
  await panel().getByRole('tab', { name: 'How it works' }).click()
  await expect(panel()).toContainText('Gives the room the air it needs.')
  await expect(panel()).toContainText(/Open\s*\d+ %/)
  await panel().getByRole('tab', { name: 'Live' }).click()
})

test('shuts the damper, and stops the air, when the room is not in use', async () => {
  await sendToCore(page, { type: 'write', point: `${DAMPER}/in-use`, value: false })
  await expect.poll(drawnOpen, { timeout: 90_000 }).toBe(0)
  for (const stream of STREAMS) {
    await expect.poll(() => drawnSpeed(stream), { timeout: 60_000 }).toBe(0)
  }
  // The other rooms still get their air.
  expect(await ofCore('supply-damper-1/air-flow')).toBeGreaterThan(100)
  expect(problems).toEqual([])
})

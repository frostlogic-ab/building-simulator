import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { goToTime } from './core-clock'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

const file = join(import.meta.dirname, '../../buildings/one-room/rooms.json')
const { rooms } = JSON.parse(readFileSync(file, 'utf8')) as { rooms: { name: string }[] }

let app: ElectronApplication
let page: Page

test.beforeAll(async () => {
  test.setTimeout(120_000)
  app = await launchApp()
  page = await app.firstWindow()
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  await app.close()
})

test('shows the room of the building file with its name and temperature', async () => {
  expect(rooms).toHaveLength(1)
  const labels = page.locator('#room-labels button')
  await expect(labels).toHaveCount(1)
  await expect(labels).toBeInViewport()
  await expect(labels).toHaveText(/^Open office \d+\.\d °C$/)
  await expect(labels).toContainText(rooms[0]?.name ?? '')
})

test('keeps the temperature as it is in the core', async () => {
  const label = page.locator('#room-labels b')
  const atMidnight = await label.innerText()
  // The BMS starts the unit at 03:00. Until then, the room gets colder.
  await goToTime(page, '2026-01-12T02:30')
  await expect(label).not.toHaveText(atMidnight)
  const inCore = await page.evaluate<number>(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    const state = await new Promise((resolve) => {
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data)
        if (message.type === 'state') resolve(message)
      })
    })
    socket.close()
    return state.points['room-unit-1/room-temperature'].true_value
  })()`)
  await expect(label).toHaveText(`${inCore.toFixed(1)} °C`)
})

test('keeps the label on the room when the camera moves', async () => {
  const label = page.locator('#room-labels button')
  const before = await label.boundingBox()
  await page.locator('#stage').focus()
  await page.keyboard.press('ArrowRight')
  await expect.poll(async () => (await label.boundingBox())?.x).not.toBe(before?.x)
})

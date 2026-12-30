import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { cpus, tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { Command } from '../src/shared/api'
import { goToTime } from './core-clock'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

/** What draws when a computer, such as one that runs the tests on GitHub, has no graphics card. */
const NO_CARD = /SwiftShader|Basic Render|llvmpipe|Paravirtual/i

const OFFICE = join(import.meta.dirname, '../../templates/office')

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

const send72 = (page: Page) =>
  sendToCore(
    page,
    ...Object.entries(SEVENTY_TWO).map(([room, value]): Command => ({
      type: 'change-physically',
      point: `${room}/people`,
      value,
    })),
    { type: 'set-mode', mode: { type: 'live' } },
  )

test.describe('an office through the day', () => {
  // One app for all, because the clock of the building only goes forward.
  test.describe.configure({ mode: 'serial', timeout: 240_000, retries: 2 })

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

  test('goes dark in the kitchen without electricity, and the people stay', async () => {
    await sendToCore(
      page,
      { type: 'change-physically', point: 'kitchen/people', value: 3 },
      { type: 'set-mode', mode: { type: 'live' } },
    )
    await expect(people()).toContainText('Kitchen: 3 people.')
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
})

test.describe('72 people', () => {
  // Another try could hide that it is too slow.
  test.describe.configure({ mode: 'serial', timeout: 240_000, retries: 0 })

  let app: ElectronApplication
  let page: Page
  let folder: string

  test.beforeAll(async () => {
    test.setTimeout(120_000)
    folder = mkdtempSync(join(tmpdir(), 'bsim-life-'))
    const building = join(folder, 'office')
    cpSync(OFFICE, building, { recursive: true, filter: (path) => basename(path) !== 'data' })
    // It begins at noon, so that no morning has to pass first.
    const file = join(building, 'building.json')
    const text = readFileSync(file, 'utf8')
    const atNoon = text.replace('"start": "2026-01-12T00:00:00"', '"start": "2026-01-12T12:00:00"')
    expect(atNoon).not.toBe(text)
    writeFileSync(file, atNoon)
    app = await launchApp({ BSIM_BUILDING: building })
    page = await app.firstWindow()
    await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  })

  test.afterAll(async () => {
    await app.close()
    rmSync(folder, { recursive: true, force: true, maxRetries: 10 })
  })

  /** The size of the picture as it is drawn, and as it is shown. The app draws it smaller when it is slow. */
  const sizes = () =>
    page.evaluate<{ drawn: number; full: number; text: string }>(`(() => {
      const { width, height, clientWidth, clientHeight } = document.querySelector('#stage')
      const most = Math.sqrt((2560 * 1440) / (clientWidth * clientHeight))
      const full = Math.round(clientWidth * Math.min(devicePixelRatio, most))
      return { drawn: width, full, text: width + ' x ' + height + ' of ' + full + ' pixels wide' }
    })()`)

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

  /** The time for a fixed calculation, in milliseconds, to see how fast the processor is now. */
  const calculation = () =>
    page.evaluate<number>(`(() => {
      const times = [0, 1, 2].map(() => {
        const start = performance.now()
        let x = 0
        for (let i = 0; i < 4e7; i++) x = (x * 31 + i) | 0
        window.kept = x
        return performance.now() - start
      })
      return times.toSorted((a, b) => a - b)[1]
    })()`)

  test('are drawn 30 times per second or more, at full resolution', async () => {
    await send72(page)
    const words = page.locator('#people-in-3d')
    await expect(words).toContainText('Restaurant: 16 people.')
    const all = (await words.textContent()) ?? ''
    const total = [...all.matchAll(/: (\d+) /g)].reduce((sum, [, count]) => sum + Number(count), 0)
    expect(total).toBe(72)

    const card = await page.evaluate<string>(`(() => {
      const gl = document.createElement('canvas').getContext('webgl2')
      const names = gl?.getExtension('WEBGL_debug_renderer_info')
      return names ? String(gl.getParameter(names.UNMASKED_RENDERER_WEBGL)) : 'Basic Render'
    })()`)
    const renderer = (await page.locator('#stage').getAttribute('data-renderer')) ?? ''
    const computer = `${renderer} on ${card}, ${cpus()[0]?.model.trim() ?? ''}`
    const hasCard = !NO_CARD.test(card)
    const tell = (description: string) => {
      test.info().annotations.push({ type: 'frame rate', description })
      // Whoever runs this on another computer wants to read it, whatever comes of the test.
      console.log(description)
    }
    // While the app starts, frames are slow. It makes the picture sharp again when they are not. On a
    // computer that cannot draw all of it, the picture stays smaller, and is measured as it is.
    const patience = Date.now() + (hasCard ? 80_000 : 0)
    while (Date.now() < patience) {
      const { drawn, full } = await sizes()
      if (drawn >= full - 1) break
      await page.waitForTimeout(1000)
    }
    const measured: { what: string; rate: number; drawn: number; full: number }[] = []

    const session = await page.context().newCDPSession(page)
    const usual = await calculation()
    const views = [
      ['the whole building', () => Promise.resolve()],
      [
        'open office 2',
        () => {
          const list = page.locator('#stage-panel')
          return list.getByRole('button', { name: 'Open office 2', exact: true }).click()
        },
      ],
    ] as const
    for (const [what, look] of views) {
      await look()
      await page.waitForTimeout(3000)
      const rate = await framesPerSecond()
      const { drawn, full, text } = await sizes()
      tell(`${rate.toFixed(0)} frames per second with ${what} in view, ${text}, ${computer}`)
      measured.push({ what, rate, drawn, full })
      // As on a slower processor. How much slower it truly is differs, so it is measured.
      await session.send('Emulation.setCPUThrottlingRate', { rate: 1.5 })
      await page.waitForTimeout(500)
      const slower = (await calculation()) / usual
      const slowRate = await framesPerSecond()
      const { text: slowText } = await sizes()
      await session.send('Emulation.setCPUThrottlingRate', { rate: 1 })
      tell(
        `${slowRate.toFixed(0)} frames per second with ${what} in view, ${slowText}, ` +
          `with the page slowed down ${slower.toFixed(1)} times`,
      )
      await page.waitForTimeout(500)
    }
    if (!hasCard) return
    for (const { what, rate, drawn, full } of measured) {
      expect.soft(rate, `Frames per second with ${what} in view`).toBeGreaterThanOrEqual(30)
      const message = `Pixels across with ${what} in view: less than all when the app is too slow`
      expect.soft(drawn, message).toBeGreaterThanOrEqual(full - 1)
    }
  })
})

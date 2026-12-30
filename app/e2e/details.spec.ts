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
  // The BMS would stop the unit for the night. Without it, only the tests decide.
  await page.evaluate(`(async () => {
    await window.buildingSimulator.startBms()
    await window.buildingSimulator.stopBms()
  })()`)
  await sendToCore(page, { type: 'write', point: 'ahu-1/auto', value: true })
})

test.afterAll(async () => {
  await app.close()
})

const panel = () => page.getByRole('complementary', { name: 'Details' })
const choice = (name: string) => page.locator('.look-at').getByRole('button', { name, exact: true })
const title = () => panel().getByRole('heading', { level: 2 })
const tab = (name: string) => panel().getByRole('tab', { name })

interface Valve {
  commanded: number
  true: number
  measured: number
}

/** The three values of the heating valve at one moment, in percent. */
async function valve(): Promise<Valve> {
  const row = panel().getByRole('row', { name: /^Heating valve/ })
  const [commanded = NaN, isTrue = NaN, measured = NaN] = (
    await row.getByRole('cell').allInnerTexts()
  ).map(Number.parseFloat)
  return { commanded, true: isTrue, measured }
}

test('shows the whole building, a room and a piece of equipment', async () => {
  await sendToCore(page, { type: 'set-mode', mode: { type: 'paused' } })
  await expect(title()).toHaveText('Building')
  await expect(panel()).toContainText(/Rooms\d+\.\d °C/)

  await choice('Open office').click()
  await expect(title()).toHaveText('Open office')
  await expect(
    panel().getByRole('img', { name: 'Open office: temperature, last 24 hours' }),
  ).toBeVisible()

  await panel().getByRole('button', { name: 'Room unit' }).click()
  await expect(title()).toHaveText('Room unit')
  await expect(choice('Room unit')).toHaveAttribute('aria-pressed', 'true')

  await choice('Air handling unit').click()
  await expect(title()).toHaveText('Air handling unit')
  await expect(panel()).toContainText('AHU-1')

  await panel().getByRole('button', { name: 'Close and show the whole building' }).click()
  await expect(title()).toHaveText('Building')
})

test('shows the heating valve move: commanded first, true after it, measured close to true', async () => {
  await sendToCore(page, { type: 'set-mode', mode: { type: 'paused' } })
  await choice('Air handling unit').click()
  const before = await valve()
  expect(before.true).toBeLessThan(20)

  await sendToCore(page, { type: 'set-hand', point: 'ahu-1/heating-valve', value: 80 })
  await expect.poll(async () => (await valve()).commanded).toBe(80)
  // Time stands still, so the valve has not moved yet.
  expect((await valve()).true).toBe(before.true)

  // The motor needs two minutes for all of its way, which is twelve seconds now.
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 10 } })
  const seen: number[] = []
  await expect
    .poll(
      async () => {
        const now = await valve()
        expect(now.commanded).toBe(80)
        expect(Math.abs(now.measured - now.true)).toBeLessThanOrEqual(2)
        seen.push(now.true)
        return now.true
      },
      { intervals: [200], timeout: 40_000 },
    )
    .toBe(80)
  expect(seen).toEqual([...seen].sort((a, b) => a - b))
  expect(seen.filter((it) => it > before.true && it < 80).length).toBeGreaterThan(3)
  await expect(panel()).toContainText('By hand')
})

test('says that the unit runs, and that it is off when the user switched it off', async () => {
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  const status = panel().locator('.status')
  await expect(status).toHaveText('Running, by hand', { timeout: 30_000 })
  await sendToCore(page, { type: 'set-auto', point: 'ahu-1/heating-valve' })
  await expect(status).toHaveText('Running')
  await sendToCore(page, { type: 'write', point: 'ahu-1/auto', value: false })
  await expect(status).toHaveText('Off')
  await sendToCore(page, { type: 'write', point: 'ahu-1/auto', value: true })

  await choice('Whole building').click()
  await expect(panel().locator('.activity li').first()).toHaveText(/AHU-1 autoOff → OnYou$/)
})

test('explains how the unit works, with live numbers', async () => {
  await choice('Air handling unit').click()
  await tab('Live').focus()
  await page.keyboard.press('ArrowRight')
  await expect(tab('How it works')).toBeFocused()
  await expect(tab('How it works')).toHaveAttribute('aria-selected', 'true')
  // The tour says it in short. All parts are below it.
  const stop = panel().getByRole('button', { name: /^The wheel saves the heat/ })
  await expect(stop).toContainText(/which is then −?\d+\.\d °C/)
  await panel().getByText('All parts, with their values').click()
  const wheel = panel().getByRole('listitem').filter({ hasText: 'the two air streams' })
  await expect(wheel).toContainText('Turns slowly between the two air streams.')
  await expect(wheel).toBeVisible()
  await expect(wheel).toContainText(/After wheel−?\d+\.\d °C/)
  await tab('Live').click()
  await expect(panel().getByRole('table')).toBeVisible()
})

/** What cannot be read in the panel, in words. It scrolls to each thing first, as a user can. */
const UNREADABLE = `(() => {
  const problems = []
  const panel = document.querySelector('#right')
  const body = panel.querySelector('.body')
  const footer = document.querySelector('footer').getBoundingClientRect()
  if (panel.getBoundingClientRect().bottom > footer.top + 0.5) problems.push('It is behind the time bar')
  if (body.scrollWidth > body.clientWidth) problems.push('It scrolls sideways')
  for (const it of panel.querySelectorAll('*')) {
    if (!(it instanceof HTMLElement) || !it.checkVisibility() || it.closest('.visually-hidden, .tip')) continue
    const hasText = [...it.childNodes].some((node) => node.nodeType === 3 && node.data.trim())
    if (!hasText) continue
    const name = it.tagName + ' ' + it.textContent.trim().slice(0, 30)
    it.scrollIntoView({ block: 'nearest' })
    const text = document.createRange()
    text.selectNodeContents(it)
    const box = text.getBoundingClientRect()
    const frame = (body.contains(it) ? body : panel).getBoundingClientRect()
    if (box.left < frame.left || box.right > frame.right + 0.5) problems.push(name + ' is cut off at the side')
    if (box.top < frame.top - 1 || box.bottom > frame.bottom + 1) problems.push(name + ' cannot be scrolled to')
    if (getComputedStyle(it).overflowX !== 'visible' && it.scrollWidth > it.clientWidth) problems.push(name + ' is cut off')
  }
  for (const row of panel.querySelectorAll('tr, .values > div')) {
    const boxes = [...row.children].map((it) => {
      const text = document.createRange()
      text.selectNodeContents(it)
      return text.getBoundingClientRect()
    })
    boxes.slice(1).forEach((box, i) => {
      if (box.width > 0 && boxes[i].right > box.left + 0.5) problems.push(row.textContent + ' overlaps')
    })
  }
  body.scrollTop = 0
  return problems
})()`

for (const [width, height] of [
  [1280, 700],
  [860, 700],
] as const) {
  test(`can be read in a window of ${String(width)} by ${String(height)} pixels`, async () => {
    await app.evaluate(
      ({ BrowserWindow }, size) => {
        BrowserWindow.getAllWindows()[0]?.setSize(size[0], size[1])
      },
      [width, height] as const,
    )
    await expect.poll(() => page.evaluate('innerWidth')).toBeLessThanOrEqual(width)
    const names = ['Whole building', 'Open office', 'Air handling unit', 'Room unit']
    for (const name of [...names, 'Heating water', 'Heating shut-off valve']) {
      await choice(name).click()
      await expect(choice(name)).toHaveAttribute('aria-pressed', 'true')
      expect(await page.evaluate(UNREADABLE)).toEqual([])
      if (!(await tab('How it works').isVisible())) continue
      await tab('How it works').click()
      expect(await page.evaluate(UNREADABLE)).toEqual([])
      await tab('Network').click()
      expect(await page.evaluate(UNREADABLE)).toEqual([])
    }
  })
}

test('has no errors', () => {
  expect(problems).toEqual([])
})

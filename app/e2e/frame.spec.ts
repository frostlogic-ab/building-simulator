import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { launchApp } from './launch'

let app: ElectronApplication
let page: Page

test.beforeAll(async () => {
  // The 3D view takes a while on a computer without a graphics card.
  test.setTimeout(120_000)
  app = await launchApp()
  page = await app.firstWindow()
  await expect(page.getByRole('button', { name: 'Pause' })).toBeEnabled()
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  await app.close()
})

/** Sets the outer width of the window, as a user does who drags its edge. */
async function setWindowWidth(width: number): Promise<void> {
  const got = await app.evaluate(({ BrowserWindow }, wanted) => {
    const [window] = BrowserWindow.getAllWindows()
    window?.setSize(wanted, 700)
    return window?.getSize()[0]
  }, width)
  expect(got).toBe(width)
  await expect.poll(() => page.evaluate('innerWidth')).toBeLessThanOrEqual(width)
}

/** What is cut off, outside the window, or on top of something else, in words. */
const PROBLEMS = `(() => {
  const problems = []
  const nameOf = (it) => it.tagName + ' ' + (it.id || it.textContent.trim().slice(0, 30))
  const boxes = (selector) =>
    [...document.querySelectorAll(selector)]
      .map((it) => ({ it, box: it.getBoundingClientRect() }))
      .filter(({ it, box }) => box.width > 1 && box.height > 1 && it.checkVisibility())

  for (const { it, box } of boxes('header *, nav *, footer *, #stage-panel *')) {
    if (box.left < -0.5 || box.top < -0.5 || box.right > innerWidth + 0.5 || box.bottom > innerHeight + 0.5)
      problems.push(nameOf(it) + ' is outside the window')
  }
  for (const { it } of boxes('header, nav, footer, header *, nav *, footer *')) {
    const { display, overflowY } = getComputedStyle(it)
    if (!(it instanceof HTMLElement) || display === 'inline') continue
    // A tight line height lets letters reach a little out of their box, which cuts nothing off.
    const isHigher = overflowY !== 'visible' && it.scrollHeight > it.clientHeight + 1
    if (it.scrollWidth > it.clientWidth + 1 || isHigher) problems.push(nameOf(it) + ' is cut off')
  }
  for (const selector of [
    'header, nav, footer, #stage-panel',
    'header h1, .building-name, header button',
    'nav button, .legend',
    '.clock, footer button, .pace, .trend',
    '.pace p',
  ]) {
    const all = boxes(selector)
    all.forEach((a, i) => {
      for (const b of all.slice(i + 1)) {
        const wide = Math.min(a.box.right, b.box.right) - Math.max(a.box.left, b.box.left)
        const high = Math.min(a.box.bottom, b.box.bottom) - Math.max(a.box.top, b.box.top)
        if (wide > 0.5 && high > 0.5) problems.push(nameOf(a.it) + ' overlaps ' + nameOf(b.it))
      }
    })
  }
  const { top } = document.querySelector('footer').getBoundingClientRect()
  for (const { it, box } of boxes('.pace p, .clock *'))
    if (box.top < top) problems.push(nameOf(it) + ' sticks out of the bar')
  return problems
})()`

for (const width of [860, 1180, 1280]) {
  test(`nothing is cut off or overlaps at a window width of ${String(width)}`, async () => {
    await setWindowWidth(width)
    for (const speed of ['1×', '600×', 'Pause']) {
      const button = page.getByRole('button', { name: speed, exact: true })
      await button.click()
      await expect(button).toHaveAttribute('aria-pressed', 'true')
      for (const system of ['Ventilation', 'Room temperatures', 'Network']) {
        await page.getByRole('button', { name: system }).click()
        expect(await page.evaluate(PROBLEMS)).toEqual([])
      }
    }
  })
}

test('cannot be made so narrow that the frame does not fit', async () => {
  const width = await app.evaluate(({ BrowserWindow }) => {
    const [window] = BrowserWindow.getAllWindows()
    window?.setSize(500, 700)
    return window?.getSize()[0]
  })
  expect(width).toBe(860)
})

test('has every control within reach of the Tab key, with a name', async () => {
  await page.getByRole('button', { name: 'Everything' }).focus()
  await page.keyboard.press('Shift+Tab')
  await page.keyboard.press('Shift+Tab')
  const names: string[] = []
  for (let i = 0; i < 16; i += 1) {
    names.push(
      await page.evaluate(`(() => {
        const it = document.activeElement
        return it.getAttribute('aria-label') ?? it.labels?.[0]?.textContent ?? it.querySelector('span')?.textContent ?? it.textContent
      })()`),
    )
    await page.keyboard.press('Tab')
  }
  expect(names).toEqual([
    'Building',
    'BMS',
    'Everything',
    'Ventilation',
    'Heating',
    'Network',
    'Room temperatures',
    'Building only',
    'A room in 3D. Drag to look around, and scroll to move closer or away.',
    'Time of day',
    'Open front',
    'Pause',
    '1×',
    '60×',
    '600×',
    'Room temperature, last 24 hours',
  ])
  await expect(page.getByRole('button', { name: 'Undo' })).toBeDisabled()
  await expect(page.getByRole('button', { name: 'Add equipment' })).toBeDisabled()
})

test('uses the controls from the keyboard', async () => {
  const button = (name: string) => page.getByRole('button', { name })

  await button('Ventilation').press('Enter')
  await expect(button('Ventilation')).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByText('26 °C')).toBeVisible()

  await button('BMS').press('Space')
  await expect(page.getByRole('region', { name: 'Building management system' })).toBeVisible()
  await button('Building').first().press('Enter')
  await expect(page.getByRole('region', { name: 'Building management system' })).toBeHidden()

  await button('60×').press('Space')
  await expect(button('60×')).toHaveAttribute('aria-pressed', 'true')
  await button('Pause').press('Space')
  await expect(button('Pause')).toHaveAttribute('aria-pressed', 'true')
  await button('Pause').press('Enter')
  await expect(button('60×')).toHaveAttribute('aria-pressed', 'true')

  await page.getByRole('img', { name: 'Room temperature, last 24 hours' }).press('ArrowLeft')
  await expect(page.locator('.tip')).toHaveText(/^\d\d:\d\d \d+\.\d °C$/)
})

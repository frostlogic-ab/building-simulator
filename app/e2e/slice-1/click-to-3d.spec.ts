import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { launchApp } from '../launch'

/** The computers at GitHub draw without a graphics card, and stand still now and then. */
const HAS_GRAPHICS_CARD = process.env['BSIM_FORCE_WEBGL'] !== '1'

// Drawing takes a while on a computer without a graphics card. One that stands still for a moment
// gets a second try, which the results then mention. An app that is slow fails both.
test.describe.configure({
  mode: 'serial',
  timeout: 240_000,
  retries: HAS_GRAPHICS_CARD ? 0 : 1,
})

/** What the spec asks, in milliseconds. */
const LIMIT = 1000
/** Each click finds the clock at another moment, and the core takes a step only every half second. */
const CLICKS = 6

/** A computer without a graphics card that needs longer than this for a picture, gets extra time. */
const SLOW_PICTURE = 50
/**
 * The extra time, in pictures. The command and the news of it each wait until one is done, the end
 * of the movement falls in the next, and that must be drawn. How long a picture takes is measured
 * before the clicks, so an app that stands still after a click gets nothing for it.
 */
const PICTURES = 4
/** The extra time is never longer than this. */
const MOST_EXTRA = 2000

let app: ElectronApplication
let page: Page

test.beforeAll(async () => {
  test.setTimeout(240_000)
  app = await launchApp()
  page = await app.firstWindow()
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 200_000 })
})

test.afterAll(async () => {
  await app.close()
})

/** Waits until the app has found the resolution that this computer can draw. */
async function settle(): Promise<void> {
  let last = -1
  await expect
    .poll(
      async () => {
        const before = last
        last = await page.evaluate<number>(`document.querySelector('#stage').width`)
        return last === before
      },
      { intervals: [4000], timeout: 60_000 },
    )
    .toBe(true)
}

/** How long one picture takes, in milliseconds: the middle one of a few. */
const timeOfPicture = () =>
  page.evaluate<number>(`(async () => {
    const times = []
    let last = await new Promise(requestAnimationFrame)
    for (let i = 0; i < 15; i++) {
      const now = await new Promise(requestAnimationFrame)
      times.push(now - last)
      last = now
    }
    return times.sort((a, b) => a - b)[7]
  })()`)

test('shows a shut valve in 3D within a second at 1x', async () => {
  await expect(page.getByRole('button', { name: '1×', exact: true })).toHaveAttribute(
    'aria-pressed',
    'true',
  )
  const seen = page.locator('#equipment-in-3d')
  const heating = page
    .getByRole('complementary', { name: 'Details' })
    .getByRole('switch', { name: 'Heating water', exact: true })
  await expect(seen).toContainText('Heating shut-off valve: valve open')
  await settle()
  const picture = await timeOfPicture()

  const isSlow = !HAS_GRAPHICS_CARD && picture > SLOW_PICTURE
  const limit = LIMIT + (isSlow ? Math.min(PICTURES * picture, MOST_EXTRA) : 0)

  // From the click to the picture that shows the valve, both taken in the page.
  await page.evaluate(`(() => {
    const seen = document.querySelector('#equipment-in-3d')
    let clicked
    let longest = 0
    window.took = []
    addEventListener('click', () => { [clicked, longest] = [performance.now(), 0] }, { capture: true })
    let before = performance.now()
    const picture = () => {
      const now = performance.now()
      longest = Math.max(longest, now - before)
      before = now
      requestAnimationFrame(picture)
    }
    requestAnimationFrame(picture)
    let last = seen.textContent.includes('Heating shut-off valve: valve open')
    new MutationObserver(() => {
      const [, how] = /Heating shut-off valve: valve (closed|open)/.exec(seen.textContent) ?? []
      if (!how || (how === 'open') === last) return
      last = how === 'open'
      window.took.push({ took: performance.now() - clicked, longest })
    }).observe(seen, { childList: true, characterData: true, subtree: true })
  })()`)
  for (let i = 0; i < CLICKS; i++) {
    await heating.click()
    await expect(seen).toContainText(
      `Heating shut-off valve: valve ${i % 2 === 0 ? 'closed' : 'open'}`,
    )
    // Not always at the same moment of a step.
    await page.waitForTimeout(170 * i)
  }
  const clicks = await page.evaluate<{ took: number; longest: number }[]>('window.took')
  const each = clicks.map((it) => `${it.took.toFixed(0)} (${it.longest.toFixed(0)})`).join(', ')
  console.log(`Each click, and the longest picture meanwhile, in ms: ${each}`)
  expect(clicks).toHaveLength(CLICKS)
  const took = clicks.map((it) => it.took)
  expect(Math.min(...took)).toBeGreaterThan(0)
  expect(Math.max(...took)).toBeLessThan(limit)

  const late = took.filter((it) => it >= LIMIT).length
  const extra = isSlow
    ? `. Without a graphics card that is too slow for the limit of 1 s, so it is ${limit.toFixed(0)} ms here: ${String(late)} of ${String(CLICKS)} clicks took longer than 1 s`
    : ''
  const again = test.info().retry > 0 ? '. This was the second try: the first one failed' : ''
  const perSecond = (1000 / picture).toFixed(0)
  test.info().annotations.push(
    {
      type: 'measured',
      description: `${Math.min(...took).toFixed(0)} to ${Math.max(...took).toFixed(0)} ms from the click to the picture with the valve, in ${String(CLICKS)} clicks`,
    },
    {
      type: 'measured',
      description: `${perSecond} pictures a second${extra}${again}`,
    },
  )
})

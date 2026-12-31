import type { Page } from '@playwright/test'

/** How many pixels across the picture is drawn, how many there are, and both in words. */
export function pixelsAcross(page: Page): Promise<{ drawn: number; full: number; text: string }> {
  return page.evaluate<{ drawn: number; full: number; text: string }>(`(() => {
    const { width, height, clientWidth, clientHeight } = document.querySelector('#stage')
    const most = Math.sqrt((2560 * 1440) / (clientWidth * clientHeight))
    const full = Math.round(clientWidth * Math.min(devicePixelRatio, most))
    return { drawn: width, full, text: width + ' x ' + height + ' of ' + full + ' pixels wide' }
  })()`)
}

/** The app waits ten seconds before it tries a sharper picture, and longer when that was too much. */
const STEADY = 15_000

/**
 * Waits until the picture is as sharp as it gets. While the app starts, frames are slow, and it draws
 * fewer pixels. Later it adds some every ten seconds, which changes the whole picture a little. On a
 * computer that cannot draw all of them, it stops when their number has stayed the same for a while.
 */
export async function untilSharp(page: Page): Promise<void> {
  let [last, since] = [0, Date.now()]
  while (Date.now() - since < STEADY) {
    const { drawn, full } = await pixelsAcross(page)
    if (drawn >= full - 1) return
    if (drawn !== last) [last, since] = [drawn, Date.now()]
    await page.waitForTimeout(500)
  }
}

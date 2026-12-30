import type { App } from 'electron'
import { DEVIATIONS } from '../shared/links'

/**
 * Whether the window may go to `target`. Only the page the app itself loaded is allowed, so a
 * reload works but no link or script can take the window to another site or file.
 */
export function isAppPage(target: string, appPage: string): boolean {
  if (!URL.canParse(target)) return false
  const to = new URL(target)
  const app = new URL(appPage)
  return to.protocol === app.protocol && to.host === app.host && to.pathname === app.pathname
}

/** The pages on the web that the app links to. No other one can be opened from it. */
const PUBLISHED: ReadonlySet<string> = new Set([DEVIATIONS])

export const isPublished = (target: string): boolean => PUBLISHED.has(target)

/**
 * Stops every window from leaving `appPage`, opening new windows or attaching web views. A link to a
 * page that is published goes to `openInBrowser`.
 */
export function keepOnAppPage(
  app: App,
  appPage: string,
  openInBrowser: (page: string) => void = () => undefined,
): void {
  app.on('web-contents-created', (_event, contents) => {
    contents.on('will-frame-navigate', (event) => {
      if (!isAppPage(event.url, appPage)) event.preventDefault()
    })
    contents.on('will-redirect', (event) => {
      if (!isAppPage(event.url, appPage)) event.preventDefault()
    })
    contents.on('will-attach-webview', (event) => {
      event.preventDefault()
    })
    contents.setWindowOpenHandler(({ url }) => {
      if (isPublished(url)) openInBrowser(url)
      return { action: 'deny' }
    })
  })
}

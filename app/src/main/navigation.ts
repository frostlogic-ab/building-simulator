import type { App } from 'electron'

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

/** Stops every window from leaving `appPage`, opening new windows or attaching web views. */
export function keepOnAppPage(app: App, appPage: string): void {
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
    contents.setWindowOpenHandler(() => ({ action: 'deny' }))
  })
}

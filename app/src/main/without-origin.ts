import type { Session } from 'electron'

/**
 * Lets the page connect to the core. The core refuses every connection with an `Origin` header,
 * because browsers add one for each web page, and Chromium adds one for the page of the app too.
 * This takes it away, but only on the way to the port of the core. A session has room for one such
 * listener.
 */
export function connectWithoutOrigin(session: Session, isCore: (port: number) => boolean): void {
  session.webRequest.onBeforeSendHeaders({ urls: ['ws://127.0.0.1/*'] }, (details, callback) => {
    const { requestHeaders } = details
    if (isCore(Number(new URL(details.url).port))) delete requestHeaders['Origin']
    callback({ requestHeaders })
  })
}

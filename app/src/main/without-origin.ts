import type { Session } from 'electron'

/**
 * Lets the page connect to the core and the BMS. Both refuse every connection with an `Origin`
 * header, because browsers add one for each web page, and Chromium adds one for the page of the app
 * too. This takes it away, but only on the way to the ports of those two. A session has room for
 * one such listener.
 */
export function connectWithoutOrigin(session: Session, isOurs: (port: number) => boolean): void {
  session.webRequest.onBeforeSendHeaders({ urls: ['ws://127.0.0.1/*'] }, (details, callback) => {
    const { requestHeaders } = details
    if (isOurs(Number(new URL(details.url).port))) delete requestHeaders['Origin']
    callback({ requestHeaders })
  })
}

import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { app, BrowserWindow } from 'electron'
import { isAppPage } from './navigation'

/** The Vite dev server under `npm run dev`, otherwise the built page. */
function appPageUrl(): string {
  const devServer = process.env['ELECTRON_RENDERER_URL']
  if (!app.isPackaged && devServer) return new URL(devServer).href
  return pathToFileURL(join(import.meta.dirname, '../renderer/index.html')).href
}

async function createWindow(appPage: string): Promise<void> {
  const window = new BrowserWindow({
    width: 1280,
    height: 800,
    webPreferences: {
      preload: join(import.meta.dirname, '../preload/index.cjs'),
      contextIsolation: true,
      sandbox: true,
      nodeIntegration: false,
    },
  })
  await window.loadURL(appPage)
}

const appPage = appPageUrl()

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

app.on('window-all-closed', () => {
  app.quit()
})

app
  .whenReady()
  .then(() => createWindow(appPage))
  .catch((error: unknown) => {
    console.error('Could not open the window:', error)
    app.exit(1)
  })

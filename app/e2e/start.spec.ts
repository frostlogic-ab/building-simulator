import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { _electron, expect, test, type ElectronApplication, type Page } from '@playwright/test'

const appFolder = join(import.meta.dirname, '..')

let app: ElectronApplication
let page: Page

test.beforeAll(async () => {
  if (!existsSync(join(appFolder, 'out/main/index.js'))) {
    throw new Error('The app is not built. Run `npm run build` first, or use `npm run e2e`.')
  }
  // Always test the built page as an app, whatever the shell that starts the test has set.
  const env = { ...process.env } as Record<string, string>
  delete env['ELECTRON_RENDERER_URL']
  delete env['ELECTRON_RUN_AS_NODE']
  app = await _electron.launch({ args: [appFolder], env })
  page = await app.firstWindow()
})

test.afterAll(async () => {
  await app.close()
})

test('opens one window titled "Building Simulator"', async () => {
  await expect(page).toHaveTitle('Building Simulator')
  await expect(page.getByRole('heading', { name: 'Building Simulator' })).toBeVisible()
  expect(app.windows()).toHaveLength(1)
})

test('keeps require and process away from the page', async () => {
  expect(await page.evaluate('typeof require')).toBe('undefined')
  expect(await page.evaluate('typeof process')).toBe('undefined')
})

test('gives the page only the preload API', async () => {
  expect(await page.evaluate('window.buildingSimulator')).toEqual({
    platform: process.platform,
    forceWebGL: process.env['BSIM_FORCE_WEBGL'] === '1',
  })
})

test('blocks inline scripts through the content security policy', async () => {
  const result = await page.evaluate(`(() => {
    const script = document.createElement('script')
    script.textContent = 'window.inlineScriptRan = true'
    document.head.append(script)
    return window.inlineScriptRan === true
  })()`)
  expect(result).toBe(false)
})

test('does not go to another site or open a new window', async () => {
  const before = page.url()
  // Runs after the listener of the app, so it sees whether the app stopped the navigation.
  await app.evaluate(({ webContents }) => {
    const [contents] = webContents.getAllWebContents()
    contents?.once('will-frame-navigate', (event) => {
      Object.assign(globalThis, { navigationStopped: event.defaultPrevented })
    })
  })
  await page.evaluate("void (location.href = 'https://example.invalid/')")
  await expect
    .poll(() =>
      app.evaluate(() => (globalThis as { navigationStopped?: boolean }).navigationStopped),
    )
    .toBe(true)

  expect(await page.evaluate("window.open('https://example.invalid/') === null")).toBe(true)
  expect(page.url()).toBe(before)
  expect(app.windows()).toHaveLength(1)
})

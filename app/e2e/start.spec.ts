import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { launchApp } from './launch'

let app: ElectronApplication
let page: Page

test.beforeAll(async () => {
  app = await launchApp()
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
  const api = await page.evaluate(`Object.fromEntries(
    Object.entries(window.buildingSimulator).map(([name, it]) => [
      name,
      typeof it === 'function' ? 'function' : it,
    ]),
  )`)
  expect(api).toEqual({
    platform: process.platform,
    forceWebGL: process.env['BSIM_FORCE_WEBGL'] === '1',
    draftVideos: false,
    createVideo: 'function',
    startCore: 'function',
    startBms: 'function',
    stopBms: 'function',
    onBmsMoved: 'function',
    restartCore: 'function',
    openBuilding: 'function',
    choice: 'function',
    startFromTemplate: 'function',
    openRecent: 'function',
    browse: 'function',
    saveAsTemplate: 'function',
    onChange: 'function',
    onSaveAsTemplate: 'function',
    examples: 'function',
    copyExample: 'function',
    bmsDevices: 'function',
    addToBms: 'function',
    removeFromBms: 'function',
    allowProgram: 'function',
  })
})

test('tells the page only the port and the key of the core', async () => {
  const address = await page.evaluate('window.buildingSimulator.startCore()')
  expect(address).toEqual({
    port: expect.any(Number),
    key: expect.stringMatching(/^[\w-]{43}$/),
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

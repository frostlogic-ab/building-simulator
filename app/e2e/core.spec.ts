import { once } from 'node:events'
import { createServer as createNetServer } from 'node:net'
import { join } from 'node:path'
import { expect, test, type Page } from '@playwright/test'
import { createServer } from 'vite'
import electronViteConfig from '../electron.vite.config'
import { launchApp } from './launch'
import { bmsOf, coreOf, pidOf } from './programs'

// Starting the app and looking for processes takes a while on a busy computer.
test.describe.configure({ mode: 'parallel', timeout: 60_000 })

const STOPPED = 'The building has stopped unexpectedly.'
const NOT_STARTED = 'The building could not start.'

function isRunning(pid: number): boolean {
  try {
    // Signal 0 only asks whether the process is there.
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

async function expectChangingTime(page: Page): Promise<void> {
  const time = page.getByRole('time')
  await expect(time).toHaveText(/^00:\d\d:\d\d$/)
  const before = await time.innerText()
  await expect(time).not.toHaveText(before)
}

test('runs the building, starts it again after a crash, and leaves no program behind', async () => {
  const app = await launchApp()
  const cores: number[] = []
  const systems: number[] = []
  try {
    const page = await app.firstWindow()
    await expect(page.locator('.building-name')).toHaveText('One room')
    await expectChangingTime(page)
    await expect(page.getByRole('alert')).toBeEmpty()

    const core = await coreOf(app)
    cores.push(core)
    const bms = await bmsOf(app)
    systems.push(bms)
    process.kill(core)
    await expect(page.getByRole('alert')).toContainText(STOPPED)
    // It finds that no device answers. After that it would go on with the time of this computer.
    await expect.poll(() => isRunning(bms), { timeout: 20_000 }).toBe(false)

    await page.getByRole('button', { name: 'Start again' }).click()
    await expect(page.getByRole('alert')).toBeEmpty()
    await expectChangingTime(page)
    cores.push(await coreOf(app))
    expect(cores[1]).not.toBe(core)
    systems.push(await bmsOf(app))
    expect(systems[1]).not.toBe(bms)
    await page.getByRole('button', { name: 'BMS' }).click()
    await expect(page.getByRole('row', { name: /Online/ }).first()).toBeVisible()
  } finally {
    await app.close()
  }
  expect([...cores, ...systems].filter(isRunning)).toEqual([])
})

test('leaves no program behind when the app itself is killed', async () => {
  const app = await launchApp()
  await expectChangingTime(await app.firstWindow())
  const programs = [await coreOf(app), await bmsOf(app)]
  const ended = once(app.process(), 'exit')
  process.kill(await pidOf(app), 'SIGKILL')
  await ended
  await expect.poll(() => programs.filter(isRunning)).toEqual([])
})

test('says why the building cannot start, and starts it when it can', async () => {
  // Below the ports that the system gives to those who ask for any, so nobody else gets it or the
  // ones after it, which the other devices use.
  const port = 20_000 + Math.floor(Math.random() * 10_000)
  // The BMS asks at this port too. Without an answer its connection would stay, and the server with it.
  const other = createNetServer((socket) => socket.destroy())

  const app = await launchApp({ BSIM_MODBUS_PORT: String(port) })
  try {
    const page = await app.firstWindow()
    await expectChangingTime(page)
    // Keeps what the window of the system would say. Nobody is there to close it.
    await app.evaluate(({ dialog }) => {
      dialog.showMessageBox = (...args: unknown[]) => {
        Object.assign(globalThis, { shown: args.at(-1) })
        return Promise.resolve({ response: 0, checkboxChecked: false })
      }
    })

    process.kill(await coreOf(app))
    await expect(page.getByRole('alert')).toContainText(STOPPED)
    other.listen(port, '127.0.0.1')
    await once(other, 'listening')
    const again = page.getByRole('button', { name: 'Start again' })
    await again.click()
    await expect(page.getByRole('alert')).toContainText(NOT_STARTED)
    // Another building can still be chosen.
    await expect(page.locator('header').getByRole('button', { name: /^One room/ })).toBeVisible()
    const shown = await app.evaluate(() => (globalThis as { shown?: { detail: string } }).shown)
    expect(shown?.detail).toContain(String(port))

    other.close()
    await once(other, 'close')
    await again.click()
    await expect(page.getByRole('alert')).toBeEmpty()
    await expectChangingTime(page)
  } finally {
    other.close()
    await app.close()
  }
})

test('also lets the page of the dev server through to the core', async () => {
  const { plugins, server: listen } = electronViteConfig.renderer ?? {}
  const server = await createServer({
    configFile: false,
    root: join(import.meta.dirname, '../src/renderer'),
    logLevel: 'error',
    plugins: plugins ?? [],
    server: { ...listen, port: 0 },
  })
  await server.listen()
  try {
    const app = await launchApp({ ELECTRON_RENDERER_URL: server.resolvedUrls?.local[0] ?? '' })
    try {
      const page = await app.firstWindow()
      expect(page.url()).toMatch(/^http:/)
      await expectChangingTime(page)
    } finally {
      await app.close()
    }
  } finally {
    await server.close()
  }
})

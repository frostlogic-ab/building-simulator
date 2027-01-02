import { type ChildProcess, spawn } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { sendToCore } from './core-commands'
import { launchApp } from './launch'

// One building for all. Each test goes on where the one before it has stopped. Drawing takes a while
// on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

const NAME = 'Smart heater (Python)'
const python = process.platform === 'win32' ? 'python' : 'python3'

let app: ElectronApplication
let page: Page
/** The user's own folder, in place of the one of the person who runs this. */
let user: string
let debuggerProcess: ChildProcess | undefined
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  user = mkdtempSync(join(tmpdir(), 'bsim-program-'))
  app = await launchApp({ BSIM_USER_FOLDER: user })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  debuggerProcess?.kill()
  await app.close()
  rmSync(user, { recursive: true, force: true, maxRetries: 10 })
})

const folder = () => join(user, 'equipment/smart-heater-python')
const panel = () => page.getByRole('complementary', { name: 'Details' })
const tab = (name: string) => panel().getByRole('tab', { name, exact: true })
const button = (name: string) => panel().getByRole('button', { name, exact: true })
const state = () => panel().locator('.program-file').getByRole('status')
const messages = () => panel().locator('.messages li')
const output = () => panel().getByLabel('What the program prints')
const pace = () => page.locator('#bottom .pace')
const time = () => page.getByRole('time')
const library = () => page.getByRole('region', { name: 'Add equipment' })
const software = () => library().getByRole('group', { name: 'Your own software' })
const listed = (status: string) =>
  page.getByRole('navigation').getByRole('button', { name: `${NAME} ${status}`, exact: true })

async function expectTimeToRun(): Promise<void> {
  const before = await time().innerText()
  await expect(time()).not.toHaveText(before)
}

/** How many messages there have been, both ways. */
const messageCount = async () =>
  Number((await panel().locator('.messages h3 span').innerText()).replace(/\D/g, ''))

test('an example is placed from the library, in a copy that the user can change', async () => {
  await page.getByRole('button', { name: 'Add equipment' }).click()
  await expect(software().getByRole('button')).toHaveText([
    /^Smart heater \(C\) Example, 2 kW$/,
    /^Smart heater \(Modbus\) Example, 2 kW$/,
    /^Smart heater \(Python\) Example, 2 kW$/,
  ])
  await software().getByRole('button', { name: NAME }).click()
  await expect(page.locator('#placing')).toBeVisible()
  expect(existsSync(join(folder(), 'smart_heater.py'))).toBe(true)
  await page.keyboard.press('Enter')

  const question = page.getByRole('dialog', { name: `Start the program of ${NAME}?` })
  await question.getByRole('button', { name: 'Start program' }).click()
  await expect(question).toBeHidden()
  await expect(panel().getByRole('heading', { name: NAME })).toBeVisible()

  // It is one of the user's own now.
  await page.getByRole('button', { name: 'Add equipment' }).click()
  await expect(software().getByRole('button')).toHaveText([
    /^Smart heater \(Python\) 2 kW$/,
    /^Smart heater \(C\) Example, 2 kW$/,
    /^Smart heater \(Modbus\) Example, 2 kW$/,
  ])
  await page.keyboard.press('Escape')
})

test('its tab shows the file, that it runs, and what is said both ways', async () => {
  await tab('Program').click()
  await expect(panel().locator('.program-file code')).toHaveText('smart_heater.py')
  await expect(panel()).toContainText(folder())
  await expect(state()).toHaveText('Runs in step')
  const sent = messages().filter({ hasText: /^sent \{"type":"step",.*"room-temperature":\d/ })
  const answered = messages().filter({ hasText: /^answer \{"type": "commands",.*"heater": \d/ })
  await expect(sent.first()).toBeVisible()
  await expect(answered.first()).toBeVisible()
  const before = await messageCount()
  await expect.poll(messageCount).toBeGreaterThan(before)

  // The other tabs are still there, and nothing else has this one.
  await tab('Network').click()
  await expect(panel().getByText('Answers', { exact: true })).toBeVisible()
  await page.keyboard.press('Escape')
  await page.locator('.look-at').getByRole('button', { name: 'Room unit' }).click()
  await expect(tab('Network')).toBeVisible()
  await expect(tab('Program')).toBeHidden()
})

test('a recording shows how it ran, and not where its files are or what it said', async () => {
  const bar = page.locator('#bottom')
  await bar.getByRole('button', { name: 'Record', exact: true }).click()
  const stop = bar.getByRole('button', { name: 'Stop recording' })
  await expect(stop).toContainText(/0:00:0[2-9]/)
  await stop.click()
  await page.getByRole('button', { name: 'Play it' }).click()
  await expect(page.locator('.replay-banner')).toContainText('Recording')

  await listed('In step').click()
  await expect(state()).toHaveText('Runs in step')
  await expect(panel()).toContainText('smart_heater.py')
  await expect(panel()).not.toContainText(folder())
  await expect(panel().locator('.messages')).toBeHidden()
  await expect(output()).toBeHidden()
  for (const name of ['Start again', 'Stop program', 'Wait for a debugger', 'Free running']) {
    await expect(button(name)).toBeDisabled()
  }

  await page.getByRole('button', { name: 'Back to the building' }).click()
  await expect(panel()).toContainText(folder())
  await expect(button('Stop program')).toBeEnabled()
  await expect(panel().locator('.messages')).toBeVisible()
  await expectTimeToRun()
})

test('it is stopped, the device goes silent, and it is started again', async () => {
  // The list of programs leads to the tab.
  await listed('In step').click()
  await expect(tab('Program')).toHaveAttribute('aria-selected', 'true')
  await button('Stop program').click()
  await expect(state()).toHaveText('Stopped')
  await expect(panel()).toContainText('you stopped it')
  await expect(panel()).toContainText('dead controller')
  await expect(panel().locator('p.status')).toHaveText('Program stopped')
  await expect(listed('Stopped')).toBeVisible()
  await expect(button('Stop program')).toBeDisabled()
  await tab('Network').click()
  await expect(panel().getByText('Silent', { exact: true })).toBeVisible()
  await expectTimeToRun()

  await tab('Program').click()
  await button('Start program').click()
  await expect(state()).toHaveText('Runs in step')
  await tab('Network').click()
  await expect(panel().getByText('Answers', { exact: true })).toBeVisible()
  await tab('Program').click()
  await button('Start again').click()
  await expect(state()).toHaveText('Runs in step', { timeout: 10_000 })
})

test('a program at a breakpoint for 5 s is waited for, in the tab and in the time bar', async () => {
  await button('Wait for a debugger').click()
  await expect(state()).toHaveText('Waiting for your program', { timeout: 10_000 })
  await expect(pace()).toContainText('Waiting for your program')
  await expect(panel()).toContainText('The building stands still until it is there')
  const place = await panel().locator('.output > code').innerText()
  const port = /127\.0\.0\.1:(\d+)$/.exec(place)?.[1] ?? ''

  // A real debugger, as the examples say.
  // Python would otherwise write files of its own into the folder. It then counts as another
  // program, and the user is asked again whether it may start.
  const env = { ...process.env, BSIM_LINK_PORT: port, PYTHONDONTWRITEBYTECODE: '1' }
  const pdb = spawn(python, ['-m', 'pdb', 'smart_heater.py'], { cwd: folder(), env })
  debuggerProcess = pdb
  let said = ''
  for (const stream of [pdb.stdout, pdb.stderr]) {
    stream.setEncoding('utf8').on('data', (text: string) => (said += text))
  }
  pdb.stdin.write('break step\ncontinue\n')
  await expect.poll(() => said).toContain('err = SETPOINT')

  await expect(state()).toHaveText('Waiting for your program')
  await expect(panel()).toContainText('It may be at a breakpoint')
  const stopped = await time().innerText()
  const waited = await messageCount()
  const end = performance.now() + 5000
  while (performance.now() < end) {
    await expect(state()).toHaveText('Waiting for your program', { timeout: 1 })
    await expect(pace()).toContainText('Waiting for your program', { timeout: 1 })
    expect(await time().innerText()).toBe(stopped)
    await sleep(250)
  }
  expect(await messageCount()).toBe(waited)

  pdb.stdin.write('clear 1\ncontinue\n')
  await expect(state()).toHaveText('Runs in step')
  await expect(pace()).toContainText('Real time')
  await expectTimeToRun()

  // The simulator starts it again, and the debugger is left alone.
  await button('Start program').click()
  await expect(button('Start again')).toBeVisible()
  await expect(state()).toHaveText('Runs in step', { timeout: 10_000 })
})

test('it runs freely when the user wants that', async () => {
  await button('Free running').click()
  await expect(state()).toHaveText('Free running')
  await expect(button('Free running')).toHaveAttribute('aria-pressed', 'true')
  await button('In step').click()
  await expect(state()).toHaveText('Runs in step')
})

test('1,000 messages in a second do not slow the 3D view', async () => {
  /** The longest time between two frames, in milliseconds, and how many there were. */
  const measure = (milliseconds: number) =>
    page.evaluate<{ longest: number; count: number }>(`new Promise((resolve) => {
      const start = performance.now()
      let [last, longest, count] = [start, 0, 0]
      const tick = () => {
        const now = performance.now()
        longest = Math.max(longest, now - last)
        last = now
        count += 1
        if (now - start < ${String(milliseconds)}) requestAnimationFrame(tick)
        else resolve({ longest, count })
      }
      requestAnimationFrame(tick)
    })`)
  const before = await measure(3000)
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 600 } })
  // Until it is up to speed, and the picture has the light of another hour.
  await sleep(1000)
  const [count, start] = [await messageCount(), performance.now()]
  const burst = await measure(5000)
  const rate = (await messageCount()) - count
  const perSecond = Math.round(rate / ((performance.now() - start) / 1000))
  await sendToCore(page, { type: 'set-mode', mode: { type: 'live' } })

  const renderer = (await page.locator('#stage').getAttribute('data-renderer')) ?? ''
  const inWords = ({ longest, count }: typeof burst, seconds: number) =>
    `longest frame ${longest.toFixed(1)} ms, ${(count / seconds).toFixed(0)} frames a second`
  const result = `${renderer}, ${String(perSecond)} messages a second: ${inWords(burst, 5)}. In real time: ${inWords(before, 3)}`
  test.info().annotations.push({ type: 'frames', description: result })
  console.log(result)
  // Without a graphics card, drawing alone takes longer than that, and so may the building.
  test.skip(process.env['BSIM_FORCE_WEBGL'] === '1', 'This needs a graphics card')
  expect(perSecond).toBeGreaterThan(1000)
  expect(burst.longest).toBeLessThan(100)
})

test('what it prints is shown, also when it fails', async () => {
  const file = join(folder(), 'smart_heater.py')
  const good = readFileSync(file, 'utf8')
  writeFileSync(file, good.replace('    err = ', '    print("Hello", undefined_name)\n    err = '))
  await button('Start again').click()
  // It is another program now.
  await page.getByRole('dialog').getByRole('button', { name: 'Start program' }).click()
  await expect(state()).toHaveText('Stopped', { timeout: 10_000 })
  await expect(output()).toContainText("name 'undefined_name' is not defined")
  writeFileSync(file, good)
})

test('a mistake in the equipment folder is shown in the tab and in the library', async () => {
  const file = join(folder(), 'equipment.json')
  const good = readFileSync(file, 'utf8')
  writeFileSync(file, good.replace('"type": "electric-heater"', '"type": "electric-heatr"'))
  const mistake = panel().locator('.mistakes li')
  await expect(mistake).toContainText('smart-heater-python/equipment.json')
  await expect(mistake).toContainText('body[0].type')
  await page.getByRole('button', { name: 'Add equipment' }).click()
  await expect(library().locator('.mistakes li')).toContainText('body[0].type')
  writeFileSync(file, good)
  await expect(library().locator('.mistakes')).toBeHidden()
  await page.keyboard.press('Escape')
  await expect(panel().locator('.mistakes')).toBeHidden()
})

test('nothing went wrong in the page', () => {
  expect(problems).toEqual([])
})

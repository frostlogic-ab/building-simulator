import { appendFile, cp, mkdtemp, readFile, rm, stat, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { launchApp } from './launch'

// It starts the app a few times, which takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'parallel', timeout: 180_000 })

const fixtures = join(import.meta.dirname, '../tests/fixtures')

let folder: string
let heater: string
let app: ElectronApplication | undefined

test.beforeEach(async () => {
  folder = await mkdtemp(join(tmpdir(), 'building-simulator-'))
  heater = join(folder, 'own-heater')
  // The program writes in its folder, and the test changes it.
  await cp(join(fixtures, 'own-heater'), heater, { recursive: true })
})

test.afterEach(async () => {
  await app?.close()
  app = undefined
  await rm(folder, { recursive: true, force: true, maxRetries: 10 })
})

/** Opens the building with the heater. The permissions are kept in a folder of the test. */
async function open(): Promise<Page> {
  app = await launchApp({
    BSIM_BUILDING: join(fixtures, 'heated-room'),
    BSIM_EQUIPMENT: heater,
    BSIM_USER_FOLDER: join(folder, 'user'),
  })
  const page = await app.firstWindow()
  await expect(page.locator('.building-name')).toHaveText('Heated room')
  // Until the building can be seen, a cover takes each click, and a message may be gone before it is.
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  await expect(page.locator('#opening')).toBeHidden()
  return page
}

async function closeApp(): Promise<void> {
  await app?.close()
  app = undefined
}

const question = (page: Page) => page.getByRole('dialog', { name: /^Start the program of/ })
const changed = (page: Page) => page.getByText('it has changed since')
const listed = (page: Page, status: string) =>
  page.getByRole('navigation').getByRole('button', { name: `Own heater ${status}` })

const panel = (page: Page) => page.getByRole('complementary', { name: 'Details' })
/** A program that is not there any more is told about, with the way to it. */
async function showProgram(page: Page): Promise<void> {
  await expect(page.locator('.message')).toContainText('The program of Own heater has stopped')
  await page.getByRole('button', { name: 'Show the program' }).click()
}

/** The number of the process of the program that was started last. */
async function programId(): Promise<number> {
  return Number(await readFile(join(heater, 'data/process'), 'utf8'))
}

const hasStarted = () =>
  stat(join(heater, 'data')).then(
    () => true,
    () => false,
  )

function isRunning(pid: number): boolean {
  try {
    // Signal 0 only asks whether the process is there.
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

test('asks before the first start, remembers the answer, and leaves no program behind', async () => {
  let page = await open()
  const dialog = question(page)
  await expect(dialog).toContainText('Start the program of Own heater?')
  // The path, and the command as in a terminal.
  await expect(dialog.locator('code').first()).toContainText(/node(\.exe)?$/)
  await expect(dialog).toContainText(/node(\.exe)? controller\.mjs --setpoint 22/)
  await expect(dialog).toContainText(heater)
  await expect(changed(page)).toBeHidden()
  // A key that was meant for something else starts nothing.
  await expect(dialog.getByRole('button', { name: 'Don’t start' })).toBeFocused()
  await expect(page.getByText('Waiting for your program')).toBeVisible()
  expect(await hasStarted()).toBe(false)

  await dialog.getByRole('button', { name: 'Start program' }).click()
  await expect(dialog).toBeHidden()
  await listed(page, 'In step').click()
  await expect(panel(page)).toContainText('Holding 22 °C')
  const first = await programId()
  expect(isRunning(first)).toBe(true)
  await closeApp()
  expect(isRunning(first)).toBe(false)

  page = await open()
  await expect(listed(page, 'In step')).toBeVisible()
  await expect(question(page)).toBeHidden()
  const second = await programId()
  expect(second).not.toBe(first)
  await closeApp()
  expect(isRunning(second)).toBe(false)
})

test('asks again when a file or the command has changed', async () => {
  let page = await open()
  await question(page).getByRole('button', { name: 'Start program' }).click()
  await expect(listed(page, 'In step')).toBeVisible()
  await closeApp()

  await appendFile(join(heater, 'controller.mjs'), '// Something else.\n')
  page = await open()
  await expect(changed(page)).toBeVisible()
  await question(page).getByRole('button', { name: 'Start program' }).click()
  await expect(listed(page, 'In step')).toBeVisible()
  await closeApp()

  const file = join(heater, 'equipment.json')
  const equipment = await readFile(file, 'utf8')
  await writeFile(file, equipment.replace('"22"', '"25"'))
  page = await open()
  await expect(changed(page)).toBeVisible()
  await expect(question(page)).toContainText('--setpoint 25')
})

test('runs the building without a program that the user does not want', async () => {
  const page = await open()
  await expect(question(page)).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(question(page)).toBeHidden()
  // The message about it came while the building opened, and may be gone.
  await listed(page, 'Stopped').click()
  const card = panel(page)
  await expect(card).toContainText('you did not allow it to start')
  // The BMS of another building must not run with this one.
  await page.getByRole('button', { name: 'BMS', exact: true }).click()
  await expect(page.getByText('This building has no BMS.')).toBeVisible()
  await expect(page.getByRole('switch', { name: 'BMS running' })).toBeDisabled()
  await page.getByRole('button', { name: 'Close the BMS' }).click()
  const time = page.getByRole('time')
  const before = await time.innerText()
  await expect(time).not.toHaveText(before)
  expect(await hasStarted()).toBe(false)

  // It asks once more when the user wants to start it after all.
  await listed(page, 'Stopped').click()
  await card.getByRole('button', { name: 'Start program' }).click()
  await question(page).getByRole('button', { name: 'Start program' }).click()
  await expect(listed(page, 'In step')).toBeVisible()
})

test('says that a program has failed, shows what it printed, and starts it again', async () => {
  const page = await open()
  await question(page).getByRole('button', { name: 'Start program' }).click()
  await expect(listed(page, 'In step')).toBeVisible()
  const card = panel(page)
  await expect(card.getByRole('tab', { name: 'Program' })).toBeHidden()
  const failed = await programId()

  await writeFile(join(heater, 'data/fail'), '')
  await showProgram(page)
  await expect(card).toContainText(/it ended \(exit (code|status): 1\)/)
  await expect(card).toContainText('dead controller')
  await expect(card).toContainText('The test makes this program fail')
  await expect(listed(page, 'Stopped')).toBeVisible()
  expect(isRunning(failed)).toBe(false)
  const time = page.getByRole('time')
  const before = await time.innerText()
  await expect(time).not.toHaveText(before)

  await rm(join(heater, 'data/fail'))
  await card.getByRole('button', { name: 'Start program' }).click()
  await expect(listed(page, 'In step')).toBeVisible()
  await expect(card).not.toContainText('it ended')
  const again = await programId()
  expect(again).not.toBe(failed)

  await card.getByRole('button', { name: 'Stop program' }).click()
  await expect(card).toContainText('you stopped it')
  await expect.poll(() => isRunning(again)).toBe(false)
})

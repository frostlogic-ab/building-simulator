import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { cp, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { expect as usual, test, type ElectronApplication, type Page } from '@playwright/test'
import { goToTime } from './core-clock'
import { sendToCore } from './core-commands'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card, and each building that opens is drawn
// anew. The page then answers late, above all when other tests run at the same time.
test.describe.configure({ mode: 'parallel', timeout: 180_000 })
const expect = usual.configure({ timeout: 30_000 })

const buildings = join(import.meta.dirname, '../../buildings')

let folder: string
let first: string
let app: ElectronApplication
let page: Page

test.beforeEach(async () => {
  folder = await mkdtemp(join(tmpdir(), 'building-simulator-files-'))
  first = await copyOf('one-room')
  app = await launchApp({ BSIM_BUILDING: first })
  page = await app.firstWindow()
  await expect(name('One room')).toBeVisible()
  await answer({})
})

test.afterEach(async () => {
  await app.close()
  await rm(folder, { recursive: true, force: true, maxRetries: 10 })
})

/** A building of the repository in the folder of the test, without what a BMS has stored. */
async function copyOf(building: string): Promise<string> {
  const copy = join(folder, building)
  const filter = (path: string) => basename(path) !== 'data'
  await cp(join(buildings, building), copy, { recursive: true, filter })
  return copy
}

/** What the user answers in the next windows of the system. */
interface Answers {
  /** The file or folder to open. Without it, the user cancels. */
  open?: string
  /** The file or folder to save in. */
  save?: string
  /** The number of the button. */
  button?: number
}

/** Answers for the user from now on, and forgets which windows were shown. */
async function answer(answers: Answers): Promise<void> {
  await app.evaluate(({ dialog }, { open, save, button }) => {
    const shown: object[] = []
    Object.assign(globalThis, { shown })
    const keep = (args: unknown[]) => shown.push(args.at(-1) as object)
    dialog.showOpenDialog = (...args: unknown[]) => {
      keep(args)
      return Promise.resolve({ canceled: !open, filePaths: open ? [open] : [] })
    }
    dialog.showSaveDialog = (...args: unknown[]) => {
      keep(args)
      return Promise.resolve({ canceled: !save, filePath: save ?? '' })
    }
    dialog.showMessageBox = (...args: unknown[]) => {
      keep(args)
      return Promise.resolve({ response: button ?? 0, checkboxChecked: false })
    }
  }, answers)
}

/** The windows of the system that were shown since the last `answer`, as text. */
const shown = () => app.evaluate(() => JSON.stringify((globalThis as { shown?: unknown }).shown))

async function choose(item: string): Promise<void> {
  await app.evaluate(({ Menu }, id) => {
    const found = Menu.getApplicationMenu()?.getMenuItemById(id)
    if (!found) throw new Error(`The menu has no ${id}`)
    ;(found.click as () => void)()
  }, item)
}

const name = (text: string) => page.locator('.building-name').getByText(text, { exact: true })
const unsaved = () => page.getByText('Not saved', { exact: true })
const undo = () => page.getByRole('button', { name: 'Undo' })
const fanSize = () => page.getByRole('slider', { name: 'Fan size', exact: true })

async function openUnit(): Promise<void> {
  const unit = page.locator('.look-at').getByRole('button', { name: 'Air handling unit' })
  await unit.click()
  await expect(fanSize()).toBeVisible()
}

async function changeFan(size: number): Promise<void> {
  await openUnit()
  await fanSize().fill(String(size))
  await expect(unsaved()).toBeVisible()
}

/** The simulated time and the measured temperature of the room. */
function now(): Promise<{ time: string; room: number }> {
  return page.evaluate(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    try {
      return await new Promise((resolve, reject) => {
        socket.addEventListener('close', () => reject(new Error('The core has gone')))
        socket.addEventListener('message', ({ data }) => {
          const { type, time, points } = JSON.parse(data)
          if (type === 'state') {
            resolve({ time, room: points['room-unit-1/room-temperature'].true_value })
          }
        })
      })
    } finally {
      socket.close()
    }
  })()`)
}

/** What the fan gives in the building that runs, and in its file, in Pa. */
function fanPressure(): Promise<number> {
  return page.evaluate(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    const { data } = await new Promise((resolve, reject) => {
      socket.addEventListener('close', () => reject(new Error('The core has gone')))
      socket.addEventListener('message', resolve, { once: true })
    })
    socket.close()
    const unit = JSON.parse(data).equipment.find(({ id }) => id === 'ahu-1')
    return unit.sizes['supply-fan-pressure'].value
  })()`)
}

function savedFanPressure(): number {
  const { equipment } = JSON.parse(readFileSync(join(first, 'equipment.json'), 'utf8')) as {
    equipment: { id: string; sizes: Record<string, { value: number }> }[]
  }
  return equipment.find(({ id }) => id === 'ahu-1')?.sizes['supply-fan-pressure']?.value ?? 0
}

/** The files of a building, without its folders. */
const filesOf = (building: string) =>
  new Map(
    readdirSync(building, { withFileTypes: true })
      .filter((entry) => entry.isFile())
      .map((entry) => [entry.name, readFileSync(join(building, entry.name), 'utf8')]),
  )

test('opens, changes, saves and reopens a building, and goes on from a saved moment', async () => {
  const before = filesOf(first)
  await choose('save')
  await expect.poll(shown).toBe('[]')
  await changeFan(140)
  expect(filesOf(first)).toEqual(before)

  await choose('save')
  await expect(unsaved()).toBeHidden()
  const after = filesOf(first)
  const changed = [...after].filter(([file, text]) => before.get(file) !== text)
  expect(changed.map(([file]) => file)).toEqual(['equipment.json'])
  expect(after.size).toBe(before.size)
  expect(savedFanPressure()).toBeGreaterThan(286)

  // The moment is the one at which the user chose the item.
  await goToTime(page, '2026-01-12T05:00')
  const then = await now()
  const moment = join(first, 'moments', 'morning.json')
  await answer({ save: moment })
  await choose('save-moment')
  await expect.poll(() => existsSync(moment)).toBe(true)
  expect(await shown()).toContain(`${then.time.slice(0, 13).replace('T', ' ')}.`)
  await goToTime(page, '2026-01-12T09:00')

  // Another building, and back.
  await answer({ open: await copyOf('radiator-room') })
  await choose('open')
  await expect(name('Room with a radiator')).toBeVisible()
  // Nothing was lost, so there is no question.
  expect(await shown()).not.toContain('Save the changes')
  await answer({ open: first })
  await choose('open')
  await expect(name('One room')).toBeVisible()
  expect(await fanPressure()).toBeCloseTo(savedFanPressure(), 3)
  expect((await now()).time < then.time).toBe(true)

  await answer({ open: moment })
  await choose('open-moment')
  // The page starts anew with the moment, and can be asked nothing while it does.
  await expect(async () => {
    expect((await now()).time >= then.time).toBe(true)
  }).toPass({ timeout: 30_000 })
  const again = await now()
  expect(again.time < '2026-01-12T05:30').toBe(true)
  expect(Math.abs(again.room - then.room)).toBeLessThan(0.05)
  await expect(page.locator('.differences')).toBeHidden()
  await expect(page.getByRole('alert')).toBeEmpty()
  // The BMS runs with it.
  await page.getByRole('button', { name: 'BMS', exact: true }).click()
  await expect(page.getByRole('row', { name: /AHU-1 supply air .*Online/ })).toBeVisible()
})

test('asks before changes are lost, also when the window closes', async () => {
  await changeFan(140)
  const other = await copyOf('radiator-room')
  await answer({ open: other, button: 2 })
  await choose('open')
  await expect.poll(shown).toContain('Save the changes to One room?')
  await expect(unsaved()).toBeVisible()
  await expect(name('One room')).toBeVisible()

  await answer({ button: 2 })
  await app.evaluate(({ BrowserWindow }) => {
    BrowserWindow.getAllWindows()[0]?.close()
  })
  await expect.poll(shown).toContain('Save the changes to One room?')
  await expect(unsaved()).toBeVisible()

  await answer({ button: 0 })
  const closed = app.waitForEvent('close')
  await app.evaluate(({ BrowserWindow }) => {
    BrowserWindow.getAllWindows()[0]?.close()
  })
  await closed
  expect(filesOf(first)).not.toEqual(filesOf(join(buildings, 'one-room')))
})

test('saves in a new folder with the settings of the BMS, and goes on there', async () => {
  await page.getByRole('button', { name: 'BMS', exact: true }).click()
  const bms = page.getByRole('region', { name: 'Building management system' })
  await bms.getByRole('tab', { name: 'Schedule' }).click()
  await bms.getByRole('slider', { name: 'Start', exact: true }).fill('8')
  await expect(bms.getByRole('button', { name: 'Tuesday, open from 08:00 to 19:00' })).toBeVisible()
  await page.getByRole('button', { name: 'Close the BMS' }).click()
  await changeFan(140)

  // It never writes over something else.
  await answer({ save: buildings })
  await choose('save-as')
  await expect.poll(shown).toContain('Choose a new folder')

  const second = join(folder, 'My building')
  await answer({ save: second })
  await choose('save-as')
  await expect(unsaved()).toBeHidden()
  await expect.poll(() => existsSync(join(second, 'bms/data/trends.sqlite'))).toBe(true)
  const setting = (building: string) => readFileSync(join(building, 'bms/control.json'), 'utf8')
  expect(setting(second)).toContain('08:00')
  expect(setting(first)).toBe(readFileSync(join(buildings, 'one-room/bms/control.json'), 'utf8'))
  expect(filesOf(first)).toEqual(filesOf(join(buildings, 'one-room')))
  // The BMS runs again, in the new folder.
  await page.getByRole('button', { name: 'BMS', exact: true }).click()
  await expect(bms.getByRole('switch', { name: 'BMS running' })).toBeChecked()
  await bms.getByRole('tab', { name: 'Overview' }).click()
  await expect(bms.getByRole('row', { name: /AHU-1 supply air .*Online/ })).toBeVisible()
  await page.getByRole('button', { name: 'Close the BMS' }).click()

  const before = filesOf(second)
  await changeFan(150)
  await choose('save')
  await expect(unsaved()).toBeHidden()
  expect(filesOf(second)).not.toEqual(before)
  expect(filesOf(first)).toEqual(filesOf(join(buildings, 'one-room')))
})

test('lists what does not match a moment, and refuses one from a newer version', async () => {
  const moment = join(first, 'moments', 'start.json')
  await answer({ save: moment })
  await choose('save-moment')
  await expect.poll(() => existsSync(moment)).toBe(true)
  await sendToCore(page, { type: 'remove', equipment: 'room-unit-1' })
  await expect(undo()).toBeEnabled()

  // The user wants the change in the building before the older moment opens.
  await answer({ open: moment, button: 0 })
  await choose('open-moment')
  const list = page.getByRole('region', { name: /The building has changed since this moment/ })
  await expect(list.getByRole('listitem').first()).toHaveText(
    'The equipment "room-unit-1" is no longer in the building',
  )
  await page.screenshot({ path: test.info().outputPath('differences.png') })
  await list.getByRole('button', { name: 'OK' }).click()
  await expect(list).toBeHidden()

  const newer = join(folder, 'newer.json')
  const text = await readFile(moment, 'utf8')
  await writeFile(newer, text.replace(/"format_version": *\d+/, '"format_version": 99'))
  await answer({ open: newer })
  await choose('open-moment')
  await expect.poll(shown).toContain('The moment was not opened')
  expect(await shown()).toContain('newer')
  // What was open still runs.
  await expect(name('One room')).toBeVisible()
  await expect(page.getByRole('alert')).toBeEmpty()
})

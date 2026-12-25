import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { Film, Shot, State } from '../src/shared/api'
import { goToTime } from './core-clock'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

// One app for all, because each test goes on where the one before it has stopped. Drawing takes a
// while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

/** The building of the test, with two short shots. */
const VALVE = 'shut-off-valve-1/open'
const camera = (x: number): Shot['camera'] => [
  { position: { x_m: x, y_m: -24, z_m: 6 }, target: { x_m: 6, y_m: 4, z_m: 2 }, duration_s: 4 },
  { position: { x_m: x + 6, y_m: -22, z_m: 8 }, target: { x_m: 6, y_m: 4, z_m: 2 }, duration_s: 0 },
]
const FILM: Film = {
  shots: [
    {
      name: 'Real time',
      speed: 1,
      view: { system: 'air' },
      caption: { title: 'Fresh air', text: '**{ahu-1/air-flow}** at {time}' },
      camera: camera(-6),
    },
    {
      name: 'Heating off',
      speed: 600,
      view: { system: 'temp' },
      caption: { title: 'Turn off the heating', text: 'The valve is {shut-off-valve-1/open}' },
      camera: camera(6),
      events: [
        { at_s: 1.5, action: { type: 'change-physically', point: VALVE, value: false } },
        { at_s: 2, action: { type: 'show', view: { system: 'heat' } } },
      ],
    },
  ],
}

let app: ElectronApplication
let page: Page
let folder: string
let building: string
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  folder = mkdtempSync(join(tmpdir(), 'bsim-film-'))
  building = join(folder, 'one-room')
  cpSync(join(import.meta.dirname, '../../buildings/one-room'), building, {
    recursive: true,
    filter: (path) => basename(path) !== 'data',
  })
  writeFileSync(join(building, 'film.json'), JSON.stringify(FILM))
  app = await launchApp({ BSIM_BUILDING: building, BSIM_USER_FOLDER: join(folder, 'user') })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  // Only the test decides, and the time stands still.
  await page.evaluate(`window.buildingSimulator.stopBms()`)
  // Someone else had the unit stopped at night. This is a change that can be undone.
  await sendToCore(page, { type: 'write', point: 'ahu-1/auto', value: true })
  await goToTime(page, '2026-01-12T10:00')
})

test.afterAll(async () => {
  await app.close()
  rmSync(folder, { recursive: true, force: true, maxRetries: 10 })
})

const button = (name: string) => page.getByRole('button', { name, exact: true })
const film = () => page.locator('#film')
const caption = () => film().locator('.caption')
const label = () => film().locator('.speed-label')
const bar = () => page.getByRole('toolbar', { name: 'Film view' })
const editor = () => page.getByRole('complementary', { name: 'Shot editor' })
const shotButton = (name: string) => bar().getByRole('button', { name, exact: true })
const banner = () => page.locator('.replay-banner')

/** Waits until this shot is in the picture, counted from 1. */
async function shotIs(number: number, state = 'playing'): Promise<void> {
  await expect(film()).toHaveAttribute('data-shot', String(number), { timeout: 30_000 })
  await expect(film()).toHaveAttribute('data-state', state)
  await expect(film().locator('.cover')).not.toHaveClass(/on/)
}

/** Drags the picture, which moves the camera round what it looks at. */
async function lookFromElsewhere(): Promise<void> {
  await page.mouse.move(400, 300)
  await page.mouse.down()
  await page.mouse.move(520, 340, { steps: 5 })
  await page.mouse.up()
}

/** Chooses an item of the File menu. */
async function choose(item: string): Promise<void> {
  await app.evaluate(({ Menu }, id) => {
    const found = Menu.getApplicationMenu()?.getMenuItemById(id)
    if (!found) throw new Error(`The menu has no ${id}`)
    ;(found.click as () => void)()
  }, item)
}

/** Everything that the core knows of the building now, asked for past the app itself. */
function everything(): Promise<State> {
  return page.evaluate(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    const state = await new Promise((resolve, reject) => {
      socket.addEventListener('close', () => reject(new Error('The core has gone')))
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data)
        if (message.type === 'state') resolve(message)
      })
    })
    socket.close()
    return state
  })()`)
}

/** What the page shows of the view that the user has chosen. */
const shownView = () =>
  page.evaluate(`[...document.querySelectorAll('#left [aria-pressed="true"], #left :checked')]
    .map((it) => it.getAttribute('aria-label') ?? it.textContent).join('\\n')`)

let before: State
let viewBefore: unknown

test('plays two shots, with captions that have live values', async () => {
  before = await everything()
  viewBefore = await shownView()
  await button('Film view').click()
  await expect(page.locator('#top')).toBeHidden()
  await expect(page.locator('#left')).toBeHidden()
  await shotIs(1)
  await expect(caption()).toContainText('Fresh air')
  await expect(caption()).toContainText(/1\d\d l\/s at 1\d:\d\d/)
  // Real time needs no label.
  await expect(label()).toBeHidden()

  await shotIs(2)
  await expect(caption()).toContainText('The valve is on')
  await expect(label()).toBeVisible()
  await expect(label()).toContainText(/^\d+×/)
  await expect(caption()).toContainText('The valve is off')
  await expect(label()).toContainText(/1[01]:\d\d$/)

  // After the last shot comes the first one again, in the building as it was.
  await shotIs(1)
  await expect(caption()).toContainText(/1\d\d l\/s at 1\d:\d\d/)
  const now = await everything()
  expect(now.points[VALVE]?.true_value).toBe(true)
  // The second shot has shown much more than a minute.
  expect(now.seconds - before.seconds).toBeLessThan(60)
})

test('hides the bar, and follows the keyboard', async () => {
  await page.keyboard.press('2')
  await shotIs(2)
  await page.keyboard.press('Space')
  await expect(film()).toHaveAttribute('data-state', 'paused')
  const stopped = (await everything()).seconds
  await expect(page.locator('body')).not.toHaveClass(/shows-bar/, { timeout: 10_000 })
  expect((await everything()).seconds).toBe(stopped)

  await page.mouse.move(300, 300)
  await expect(page.locator('body')).toHaveClass(/shows-bar/)
  // The speed is there until the user turns it off, also without the caption.
  await page.keyboard.press('c')
  await expect(caption()).toBeHidden()
  await expect(label()).toBeVisible()
  await bar().getByRole('button', { name: 'Speed', exact: true }).click()
  await expect(label()).toBeHidden()
  await page.keyboard.press('s')
  await expect(label()).toBeVisible()
  await page.keyboard.press('c')
  await expect(caption()).toBeVisible()

  // A question of the File menu is seen, and has the keys for itself.
  await choose('save-as-template')
  const question = page.getByRole('dialog', { name: 'Save this building as a template' })
  await expect(question).toBeVisible()
  await question.getByRole('textbox').fill('')
  await page.keyboard.type('cs')
  await expect(question.getByRole('textbox')).toHaveValue('cs')
  await expect(caption()).toBeVisible()
  await expect(label()).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(question).toBeHidden()
  await expect(film()).toBeVisible()

  await page.keyboard.press('ArrowLeft')
  await shotIs(1)
})

test('makes a new shot from the view, and previews it', async () => {
  await page.keyboard.press('e')
  await shotIs(1, 'editing')
  await expect(editor()).toBeVisible()
  await expect(editor().getByRole('list', { name: 'Shots', exact: true })).toContainText(
    'Heating off',
  )

  await editor().getByRole('button', { name: 'New shot from this view' }).click()
  await shotIs(3, 'editing')
  await editor().getByLabel('Name', { exact: true }).fill('My shot')
  await editor().getByLabel('Caption', { exact: true }).fill('It is {time}')
  await editor().getByLabel('Speed of time (×)').fill('60')
  await page.keyboard.press('Tab')
  await expect(shotButton('My shot')).toBeVisible()

  // The user looks at the building from another side, and adds that view.
  await lookFromElsewhere()
  await editor().getByRole('button', { name: 'Add camera point from this view' }).click()
  const points = editor().getByRole('list', { name: 'Camera points' }).getByRole('listitem')
  await expect(points).toHaveCount(2)
  await editor().getByRole('spinbutton', { name: 'Seconds from camera point 1' }).fill('2')
  await page.keyboard.press('Tab')
  await editor().getByRole('button', { name: 'Move camera point 2 up' }).click()
  await expect(
    editor().getByRole('spinbutton', { name: 'Seconds from camera point 1' }),
  ).toHaveValue('2')
  await editor().getByRole('button', { name: 'Move My shot up' }).click()
  // The shot that is edited has moved, and the bar and the picture still have that one.
  await expect(shotButton('My shot')).toHaveAttribute('aria-pressed', 'true')
  await expect(shotButton('Heating off')).toHaveAttribute('aria-pressed', 'false')
  await expect(film()).toHaveAttribute('data-shot', '2')
  await expect(caption()).toContainText(/^It is 10:/)

  // A click on a button does not take the focus from the field, and still nothing typed is lost.
  const shots = editor().getByRole('list', { name: 'Shots', exact: true })
  const seconds = editor().getByRole('spinbutton', { name: 'Seconds from camera point 1' })
  const title = editor().getByLabel('Caption', { exact: true })
  await title.fill('Typed, and then another shot')
  await shots.getByRole('button', { name: /^Heating off/ }).click()
  await expect(title).toHaveValue('Turn off the heating')
  await shotIs(3, 'editing')
  await shots.getByRole('button', { name: /^My shot/ }).click()
  await expect(title).toHaveValue('Typed, and then another shot')
  await shotIs(2, 'editing')
  await title.fill('It is {time}')
  await editor().getByRole('button', { name: 'Add camera point from this view' }).click()
  await expect(points).toHaveCount(3)
  await expect(title).toHaveValue('It is {time}')
  await seconds.fill('0')
  await editor().getByRole('button', { name: 'Remove camera point 3' }).click()
  await editor().getByRole('button', { name: 'Remove camera point 2' }).click()
  await expect(points).toHaveCount(1)
  // What is left would take no time, which no building may have.
  await expect(editor().getByRole('spinbutton', { name: 'Seconds at camera point 1' })).toHaveValue(
    '4',
  )
  await expect(editor().getByRole('status')).toContainText('The building has these shots now')
  await lookFromElsewhere()
  await editor().getByRole('button', { name: 'Add camera point from this view' }).click()
  await seconds.fill('2')
  await expect(bar().locator('.shots button')).toHaveText(['Real time', 'My shot', 'Heating off'])

  await editor().getByRole('button', { name: 'Preview' }).click()
  await expect(editor()).toBeHidden()
  await expect(caption()).toContainText(/It is 10:\d\d/)
  await expect(label()).toContainText('60×')
  // It comes back by itself when the shot is over.
  await expect(editor()).toBeVisible({ timeout: 30_000 })
  await editor().getByRole('button', { name: 'Done' }).click()
  await expect(editor()).toBeHidden()
})

test('leaves the building as it was, and saves the shot with it', async () => {
  // While the heating is shut in a shot, which must not be saved.
  await page.keyboard.press('3')
  await shotIs(3)
  await expect(caption()).toContainText('The valve is off')
  await page.keyboard.press('Escape')
  await expect(film()).toBeHidden()
  await expect(page.locator('#top')).toBeVisible()

  const after = await everything()
  // The shots belong to the building, and that has a new one now.
  expect(after).toEqual({ ...before, has_unsaved_changes: true })
  expect(await shownView()).toEqual(viewBefore)
  await expect(page.locator('.clock time')).toHaveAttribute('datetime', before.time)

  await choose('save')
  await expect(page.locator('.unsaved')).toBeHidden()
  const { shots } = JSON.parse(readFileSync(join(building, 'film.json'), 'utf8')) as Film
  expect(shots.map(({ name }) => name)).toEqual(['Real time', 'My shot', 'Heating off'])
  const { speed, caption: said, camera: way } = shots[1] ?? {}
  expect({ speed, said }).toEqual({ speed: 60, said: { title: 'It is {time}' } })
  expect(way?.map((it) => it.duration_s)).toEqual([2, 0])
  expect(way?.[0]?.position).not.toEqual(way?.[1]?.position)
  expect(shots[2]).toEqual(FILM.shots[1])
  const equipment = readFileSync(join(building, 'equipment.json'), 'utf8')
  const original = join(import.meta.dirname, '../../buildings/one-room/equipment.json')
  expect(equipment).toBe(readFileSync(original, 'utf8').replaceAll('\r\n', '\n'))
})

test('says why it cannot be opened while the run is recorded', async () => {
  await button('Record').click()
  await expect(button('Stop recording')).toBeVisible()
  await button('Film view').click()
  await expect(page.locator('.message')).toContainText('a recording cannot go back')
  await expect(page.locator('#top')).toBeVisible()
  await button('600×').click()
  await expect(button('Stop recording')).toContainText(/0:(1\d|[2-5]\d):\d\d/, { timeout: 60_000 })
  await button('Pause').click()
  await button('Stop recording').click()
  await expect(button('Record')).toBeVisible()
})

test('plays a shot with a recording, and changes nothing in it', async () => {
  const live = await everything()
  await button('Recordings').click()
  await page
    .getByRole('region', { name: 'Recordings' })
    .getByRole('button', { name: /^Play / })
    .click()
  await expect(banner()).toContainText('Recording')
  await button('Pause').click()
  const shown = await page.locator('.clock time').getAttribute('datetime')

  await button('Film view').click()
  await shotIs(1)
  await expect(caption()).toContainText(/1\d\d l\/s at 10:\d\d/)
  await page.keyboard.press('3')
  await shotIs(3)
  await expect(label()).toContainText('600×')
  // Past the time of the event, which is left out. What the shot shows is not.
  await expect(page.locator('#room-labels button').first()).toBeHidden()
  await expect(caption()).toContainText('The valve is on')
  await expect(film().locator('.film-message')).toBeEmpty()
  await page.keyboard.press('Escape')
  await expect(film()).toBeHidden()
  await expect(banner()).toContainText('Recording')
  await expect(page.locator('.clock time')).toHaveAttribute('datetime', shown ?? '')

  await button('Back to the building').click()
  await expect(banner()).toBeEmpty()
  expect((await everything()).points).toEqual(live.points)
})

/** The shots that the core has now. */
const filmInCore = () =>
  page.evaluate<Film>(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    const model = await new Promise((resolve, reject) => {
      socket.addEventListener('close', () => reject(new Error('The core has gone')))
      socket.addEventListener('message', ({ data }) => resolve(JSON.parse(data)), { once: true })
    })
    socket.close()
    return model.film
  })()`)

test('has nothing of the last film in the picture when it is opened again', async () => {
  const wasHidden = await page.evaluate(`(async () => {
    const film = document.querySelector('#film')
    document.querySelector('.film-button').click()
    while (film.hidden) await new Promise(requestAnimationFrame)
    return ['.caption', '.speed-label'].map((it) => film.querySelector(it).hidden)
  })()`)
  expect(wasHidden).toEqual([true, true])
  await shotIs(1)
})

test('leaves the camera and the focus where the user has them in the editor', async () => {
  await page.keyboard.press('e')
  await shotIs(1, 'editing')
  const add = editor().getByRole('button', { name: 'Add camera point from this view' })
  const title = editor().getByLabel('Caption', { exact: true })
  /** Where the last camera point of the first shot is, after another one is added. */
  const addPoint = async () => {
    // The camera may still glide a little.
    await page.waitForTimeout(800)
    const count = (await filmInCore()).shots[0]?.camera.length ?? 0
    await add.click()
    await expect.poll(async () => (await filmInCore()).shots[0]?.camera.length).toBe(count + 1)
    return (await filmInCore()).shots[0]?.camera.at(-1)
  }
  await lookFromElsewhere()
  const framed = await addPoint()
  await editor().getByLabel('Highest floor').selectOption('Floor 1')
  await editor().getByLabel('Open up').selectOption('Air handling unit')
  const [from, to] = [framed?.position, (await addPoint())?.position]
  // The last of the glide takes a while.
  const apart = Math.hypot(
    ...(['x_m', 'y_m', 'z_m'] as const).map((it) => (from?.[it] ?? NaN) - (to?.[it] ?? NaN)),
  )
  expect(apart).toBeLessThan(0.1)

  await page.locator('#stage').focus()
  await page.keyboard.press('ArrowRight')
  expect((await addPoint())?.target).not.toEqual(framed?.target)

  // A number that was changed does not take the next field away.
  await editor().getByRole('spinbutton', { name: 'Seconds from camera point 1' }).fill('3')
  await title.click()
  await expect(title).toBeFocused()
  await title.press('End')
  await page.keyboard.type(' for all')
  // Without waiting for anything.
  await editor().getByRole('button', { name: 'Done' }).click()
  await shotIs(1)
  await expect(caption()).toContainText('Fresh air for all')
  const first = (await filmInCore()).shots[0]
  expect(first?.caption?.title).toBe('Fresh air for all')
  expect(first?.camera[0]?.duration_s).toBe(3)
  await page.keyboard.press('Escape')
  await expect(film()).toBeHidden()
})

test('lets the BMS go on from what it had decided before the film', async () => {
  await page.evaluate(`window.buildingSimulator.startBms()`)
  await goToTime(page, '2026-01-12T18:45')
  // Someone switches the unit off, which the BMS had asked for before and leaves alone.
  await sendToCore(page, { type: 'write', point: 'ahu-1/auto', value: false })
  const minutesLater = async (minutes: number) => {
    const from = (await everything()).seconds
    await button('60×').click()
    await expect.poll(async () => (await everything()).seconds - from).toBeGreaterThan(minutes * 60)
    await button('Pause').click()
  }
  await minutesLater(1)
  const isOn = async () => (await readFromCore(page, 'ahu-1/auto'))?.commanded
  expect(await isOn()).toBe(false)

  // At 19:00 in the shot, the BMS decides that the unit stops for the night.
  await button('Film view').click()
  await shotIs(1)
  await page.keyboard.press('3')
  await shotIs(3)
  await expect(label()).toContainText(/19:\d\d/)
  await page.keyboard.press('Escape')
  await expect(film()).toBeHidden()
  await minutesLater(1)
  expect((await everything()).time < '2026-01-12T19:00').toBe(true)
  expect(await isOn()).toBe(false)
  expect(problems).toEqual([])
})

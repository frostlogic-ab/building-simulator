import { cpSync, existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { ALL_FORMATS, EncodedPacketSink, FilePathSource, Input } from 'mediabunny'
import type { Film } from '../src/shared/api'
import { goToTime } from './core-clock'
import { launchApp } from './launch'

// One recording for all. Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 300_000 })

const FILM: Film = {
  shots: [
    {
      name: 'Two seconds',
      speed: 60,
      view: { system: 'air' },
      caption: { title: 'Fresh air', text: '**{ahu-1/air-flow}** at {time}' },
      camera: [
        {
          position: { x_m: -6, y_m: -24, z_m: 6 },
          target: { x_m: 6, y_m: 4, z_m: 2 },
          duration_s: 2,
        },
        {
          position: { x_m: 0, y_m: -22, z_m: 8 },
          target: { x_m: 6, y_m: 4, z_m: 2 },
          duration_s: 0,
        },
      ],
    },
  ],
}
/** 2 s with 30 frames in each. */
const FRAMES = 60

let app: ElectronApplication
let page: Page
let folder: string
/** Where the videos of the test are saved, and nothing else. */
let videos: string
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(240_000)
  folder = mkdtempSync(join(tmpdir(), 'bsim-export-'))
  videos = mkdtempSync(join(folder, 'videos-'))
  const building = join(folder, 'one-room')
  cpSync(join(import.meta.dirname, '../../buildings/one-room'), building, {
    recursive: true,
    filter: (path) => basename(path) !== 'data',
  })
  writeFileSync(join(building, 'film.json'), JSON.stringify(FILM))
  app = await launchApp({
    BSIM_BUILDING: building,
    BSIM_USER_FOLDER: join(folder, 'user'),
    // Without a graphics card, a frame in Film quality takes many seconds. A draft has all the rest.
    BSIM_DRAFT_VIDEOS: process.env['BSIM_FORCE_WEBGL'] ?? '',
  })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  await goToTime(page, '2026-01-12T10:00')
})

test.afterAll(async () => {
  await app.close()
  rmSync(folder, { recursive: true, force: true, maxRetries: 10 })
})

const button = (name: string) => page.getByRole('button', { name, exact: true })
const panel = () => page.getByRole('region', { name: 'Export video' })
const inPanel = (name: string) => panel().getByRole('button', { name, exact: true })

/** Opens the panel with its key, because the bar with the button hides when nobody moves the mouse. */
async function openPanel(): Promise<void> {
  await button('Film view').click()
  await expect(page.locator('#film')).toHaveAttribute('data-state', 'playing')
  await page.keyboard.press('x')
  await expect(panel()).toBeVisible()
}

/** Answers the question where to save the video. */
async function saveAs(name: string): Promise<string> {
  const path = join(videos, name)
  await app.evaluate(({ dialog }, filePath) => {
    dialog.showSaveDialog = () => Promise.resolve({ canceled: false, filePath })
  }, path)
  return path
}

/** The frames of the export that begins next, in the order in which they are drawn. */
interface Drawn {
  readonly frame: number
  readonly camera: unknown
}

async function watchFrames(): Promise<() => Promise<Drawn[]>> {
  await page.evaluate(`(() => {
    const canvas = document.querySelector('.export canvas')
    window.drawn = []
    window.watching?.disconnect()
    window.watching = new MutationObserver(() => {
      const { frame, camera } = canvas.dataset
      window.drawn.push({ frame: Number(frame), camera: JSON.parse(camera) })
    })
    window.watching.observe(canvas, { attributeFilter: ['data-frame'] })
  })()`)
  return () => page.evaluate<Drawn[]>('window.drawn')
}

/** Hides the window, or shows it again. */
async function setMinimized(isMinimized: boolean): Promise<void> {
  await app.evaluate(({ BrowserWindow }, hide) => {
    const [window] = BrowserWindow.getAllWindows()
    if (hide) window?.minimize()
    else window?.restore()
  }, isMinimized)
}

/** Exports the film, and gives what was drawn. */
async function exportTo(name: string, isHidden = false): Promise<{ path: string; drawn: Drawn[] }> {
  const path = await saveAs(name)
  const drawn = await watchFrames()
  await inPanel('Export…').click()
  await expect(inPanel('Cancel')).toBeVisible()
  if (isHidden) await setMinimized(true)
  await expect(panel().getByRole('status')).toHaveText(`The video is saved as ${name}.`, {
    timeout: 240_000,
  })
  if (isHidden) await setMinimized(false)
  return { path, drawn: await drawn() }
}

/** What is in the file of a video. */
async function read(path: string) {
  const input = new Input({ formats: ALL_FORMATS, source: new FilePathSource(path) })
  try {
    const track = await input.getPrimaryVideoTrack()
    if (!track) throw new Error('The file has no video')
    const times: number[] = []
    for await (const packet of new EncodedPacketSink(track).packets()) times.push(packet.timestamp)
    return {
      codec: await track.getCodec(),
      size: [await track.getDisplayWidth(), await track.getDisplayHeight()],
      seconds: await track.computeDuration(),
      times: times.toSorted((a, b) => a - b),
    }
  } finally {
    input.dispose()
  }
}

test('without a recording, the panel says how to make one', async () => {
  await openPanel()
  await expect(panel()).toContainText('A video is made from a recording')
  await expect(inPanel('Export…')).toBeHidden()
  await inPanel('Close').click()
  await expect(panel()).toBeHidden()
  await page.keyboard.press('Escape')
  await expect(page.locator('#film')).toBeHidden()
})

let first: Drawn[] = []

test('2 seconds in Full HD have the right size, length and number of frames', async () => {
  await button('Record').click()
  await button('600×').click()
  await expect(page.locator('.clock time')).toHaveAttribute('datetime', /T(10:[1-9]|1[1-9])/)
  await button('Pause').click()
  await button('Stop recording').click()
  await button('Recordings').click()
  const list = page.getByRole('region', { name: 'Recordings' })
  await list.getByRole('button', { name: /^Play / }).click()
  await expect(page.locator('.replay-banner')).toBeVisible()

  await openPanel()
  await panel().getByLabel('Size').selectOption({ label: 'Full HD (1920 × 1080)' })
  await panel().getByLabel('Frames').selectOption({ label: '30 per second' })
  const { path, drawn } = await exportTo('first.mp4')
  first = drawn

  const video = await read(path)
  expect(video.codec).toBe('avc')
  expect(video.size).toEqual([1920, 1080])
  expect(video.seconds).toBeCloseTo(2, 2)
  expect(video.times).toHaveLength(FRAMES)
  // Each frame is shown for as long as the others.
  for (const [at, time] of video.times.entries()) expect(time).toBeCloseTo(at / 30, 3)
  expect(readdirSync(videos)).toEqual(['first.mp4'])
})

test('the same shot gives the same frames again, also when the window is hidden', async () => {
  const { path, drawn } = await exportTo('second.mp4', true)
  expect((await read(path)).times).toHaveLength(FRAMES)
  expect(first.map(({ frame }) => frame)).toEqual([...Array(FRAMES).keys()])
  // The camera moves in each frame.
  expect(new Set(first.map(({ camera }) => JSON.stringify(camera))).size).toBe(FRAMES)
  expect(drawn).toEqual(first)
})

test('an export that is cancelled leaves no file', async () => {
  const path = await saveAs('cancelled.mp4')
  const before = readdirSync(videos)
  const drawn = await watchFrames()
  await inPanel('Export…').click()
  await expect.poll(async () => (await drawn()).length, { timeout: 100_000 }).toBeGreaterThan(3)
  // Something is there while it is written.
  expect(readdirSync(videos).length).toBeGreaterThan(before.length)
  await inPanel('Cancel').click()
  await expect(panel().getByRole('status')).toContainText('The export was cancelled')
  expect((await drawn()).length).toBeLessThan(FRAMES)
  expect(existsSync(path)).toBe(false)
  expect(readdirSync(videos)).toEqual(before)
  // The film view is as it was before.
  await inPanel('Close').click()
  await expect(page.locator('#film')).toHaveAttribute('data-state', 'playing')
  expect(problems).toEqual([])
})

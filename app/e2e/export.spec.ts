import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { ALL_FORMATS, EncodedPacketSink, FilePathSource, Input } from 'mediabunny'
import type { Film, Shot } from '../src/shared/api'
import { goToTime } from './core-clock'
import { launchApp } from './launch'

// One recording for all. Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 300_000 })

type Point = Shot['camera'][number]['position']

/** Half a second, the shortest there is, that shows the temperature of the room. */
const still = (name: string, position: Point, target: Point): Shot => ({
  name,
  speed: 1,
  view: { system: 'temp' },
  camera: [{ position, target, duration_s: 0.5 }],
})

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
    // The room has a label with its temperature, which can be seen from the open side, in the north.
    still('Room', { x_m: 6, y_m: 32, z_m: 6 }, { x_m: 6, y_m: 4, z_m: 2 }),
    // The corner of the room where the label belongs, in the north-east, is outside the picture.
    still('Corner away', { x_m: 0, y_m: 17, z_m: 3 }, { x_m: 0, y_m: 4, z_m: 3 }),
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
  await openPanelWithKey()
}

async function openPanelWithKey(): Promise<void> {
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
  /** What is written in the picture. */
  readonly texts: string
  /** The label of the room. */
  readonly label: {
    readonly left: number
    readonly top: number
    readonly isHidden: boolean
    /** The square with the colour of the temperature: its middle, and that colour. */
    readonly square: readonly [x: number, y: number]
    readonly colour: string
  } | null
}

/** Chooses the only shot to export. */
async function chooseShot(name: string): Promise<void> {
  for (const shot of FILM.shots) {
    await panel()
      .getByRole('group', { name: 'Shots' })
      .getByLabel(shot.name)
      .setChecked(shot.name === name)
  }
}

async function watchFrames(): Promise<() => Promise<Drawn[]>> {
  await page.evaluate(`(() => {
    const canvas = document.querySelector('.export canvas')
    window.drawn = []
    window.watching?.disconnect()
    window.watching = new MutationObserver(() => {
      const { frame, camera } = canvas.dataset
      const texts = [...document.querySelectorAll('#film .film-texts > *, #room-labels')]
        .map((it) => (it.hidden ? '' : it.textContent))
        .join(' | ')
      const button = document.querySelector('#room-labels button')
      const { left, top } = button?.getBoundingClientRect() ?? {}
      const square = button?.querySelector('i')
      const at = square?.getBoundingClientRect()
      const label = button && {
        left,
        top,
        isHidden: button.classList.contains('no-room'),
        square: [at.left + at.width / 2, at.top + at.height / 2],
        colour: square.style.background,
      }
      if (frame === '45') {
        const small = new OffscreenCanvas(960, 540).getContext('2d')
        small.drawImage(canvas, 0, 0, 960, 540)
        window.pictures = [...(window.pictures ?? []), small.getImageData(0, 0, 960, 540).data]
      }
      window.drawn.push({ frame: Number(frame), camera: JSON.parse(camera), texts, label })
    })
    window.watching.observe(canvas, { attributeFilter: ['data-frame'] })
  })()`)
  return () => page.evaluate<Drawn[]>('window.drawn')
}

/** How much of frame 45 is another colour in the last two exports that had one, from 0 to 1. */
const changed = () =>
  page.evaluate<number>(`(() => {
    const [one, other] = window.pictures.slice(-2)
    return one.filter((value, at) => Math.abs(value - other[at]) > 12).length / one.length
  })()`)

/** Hides the window, or shows it again. */
async function setMinimized(isMinimized: boolean): Promise<void> {
  await app.evaluate(({ BrowserWindow }, hide) => {
    const [window] = BrowserWindow.getAllWindows()
    if (hide) window?.minimize()
    else window?.restore()
  }, isMinimized)
}

/** Exports the film, and gives what was drawn. `saved` is what the panel must say of the file. */
async function exportTo(
  name: string,
  { isHidden = false, saved = `The video is saved as ${name}.` } = {},
): Promise<{ path: string; drawn: Drawn[] }> {
  const path = await saveAs(name)
  const drawn = await watchFrames()
  await inPanel('Export…').click()
  await expect(inPanel('Cancel')).toBeVisible()
  if (isHidden) await setMinimized(true)
  await expect(panel().getByRole('status')).toHaveText(saved, {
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

/** A part of the picture, as shares of its width and height. */
type Area = readonly [left: number, top: number, right: number, bottom: number]

/**
 * Decodes the first frame of each video in the page, because Node cannot. `measure` is a function in
 * the page that gets their pixels, which are 1920 wide.
 */
async function inFirstFrames<T>(paths: readonly string[], measure: string): Promise<T> {
  const frames = await Promise.all(
    paths.map(async (path) => {
      const input = new Input({ formats: ALL_FORMATS, source: new FilePathSource(path) })
      try {
        const track = await input.getPrimaryVideoTrack()
        const config = await track?.getDecoderConfig()
        const packet = track && (await new EncodedPacketSink(track).getFirstPacket())
        if (!config || !packet) throw new Error('The file has no video')
        const base64 = (bytes: Uint8Array) => Buffer.from(bytes).toString('base64')
        // Node has no types for a decoder.
        const { codec, description } = config as { codec: string; description?: unknown }
        if (!(description instanceof Uint8Array)) throw new Error('The decoder needs more')
        return { codec, description: base64(description), data: base64(packet.data) }
      } finally {
        input.dispose()
      }
    }),
  )
  return page.evaluate<T>(`(async () => {
    const [width, height] = [1920, 1080]
    const bytesOf = (text) => Uint8Array.from(atob(text), (it) => it.charCodeAt(0))
    const decode = async ({ codec, description, data }) => {
      const context = new OffscreenCanvas(width, height).getContext('2d')
      const decoder = new VideoDecoder({
        output: (frame) => {
          context.drawImage(frame, 0, 0, width, height)
          frame.close()
        },
        error: (error) => console.error(error),
      })
      decoder.configure({ codec, description: bytesOf(description) })
      decoder.decode(new EncodedVideoChunk({ type: 'key', timestamp: 0, data: bytesOf(data) }))
      await decoder.flush()
      decoder.close()
      return context.getImageData(0, 0, width, height).data
    }
    const frames = await Promise.all(${JSON.stringify(frames)}.map(decode))
    return (${measure})(frames, width, height)
  })()`)
}

/** How much of each area is clearly another colour in two videos, from 0 to 1. */
const difference = (one: string, other: string, areas: readonly Area[]): Promise<number[]> =>
  inFirstFrames(
    [one, other],
    `([one, other], width, height) =>
      ${JSON.stringify(areas)}.map(([left, top, right, bottom]) => {
        let [all, different] = [0, 0]
        for (let y = Math.round(top * height); y < bottom * height; y++) {
          for (let x = Math.round(left * width); x < right * width; x++) {
            const at = (y * width + x) * 4
            const by = [0, 1, 2].map((it) => Math.abs(one[at + it] - other[at + it]))
            all += 1
            if (Math.max(...by) > 50) different += 1
          }
        }
        return different / all
      })`,
  )

/** The red, green and blue at some places in a video, given in pixels. */
const coloursIn = (
  path: string,
  places: readonly (readonly [x: number, y: number])[],
): Promise<number[][]> =>
  inFirstFrames(
    [path],
    `([pixels], width) =>
      ${JSON.stringify(places)}.map(([x, y]) => {
        const at = (Math.floor(y) * width + Math.floor(x)) * 4
        return [...pixels.slice(at, at + 3)]
      })`,
  )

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
  await chooseShot('Two seconds')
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
  const { path, drawn } = await exportTo('second.mp4', { isHidden: true })
  expect((await read(path)).times).toHaveLength(FRAMES)
  expect(first.map(({ frame }) => frame)).toEqual([...Array(FRAMES).keys()])
  // The camera moves in each frame.
  expect(new Set(first.map(({ camera }) => JSON.stringify(camera))).size).toBe(FRAMES)
  // The numbers and the clock in the picture also change in the same frames.
  expect(new Set(first.map(({ texts }) => texts)).size).toBeGreaterThan(1)
  expect(drawn).toEqual(first)
  // What flows and turns is in the same places too.
  expect(await changed()).toBeLessThan(0.0005)
})

test('a video has all of its movement, also when the user wants less', async () => {
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await exportTo('less motion.mp4')
  await page.emulateMedia({ reducedMotion: null })
  expect(await changed()).toBeLessThan(0.0005)
})

test('the label of a room looks as in the film view', async () => {
  await chooseShot('Room')
  const { path, drawn } = await exportTo('room.mp4')
  const label = drawn[0]?.label
  if (!label) throw new Error('The room has no label')
  expect(label.isHidden).toBe(false)
  const [square] = await coloursIn(path, [label.square])
  const wanted = (label.colour.match(/\d+/g) ?? []).slice(0, 3).map(Number)
  expect(wanted).toHaveLength(3)
  for (const [at, value] of wanted.entries()) {
    expect(Math.abs((square?.[at] ?? -999) - value)).toBeLessThan(40)
  }
})

test('a label that has no place in the picture is not in the video', async () => {
  await chooseShot('Corner away')
  const { path, drawn } = await exportTo('corner-away.mp4')
  const label = drawn[0]?.label
  if (!label) throw new Error('The room has no label')
  expect(label.isHidden).toBe(true)
  // It would be dark there, over the sky.
  const at = [2, 9.5, 17].map((down) => [label.left + 3, label.top + down] as const)
  for (const colour of await coloursIn(path, at)) expect(Math.max(...colour)).toBeGreaterThan(70)
  await chooseShot('Two seconds')
})

test('the captions and the speed are in the picture only when they are wanted', async () => {
  const CAPTION: Area = [0.04, 0.76, 0.3, 0.9]
  const SPEED: Area = [0.9, 0.05, 0.96, 0.12]
  const MIDDLE: Area = [0.35, 0.2, 0.85, 0.7]
  const areas = [CAPTION, SPEED, MIDDLE]
  const whole = join(videos, 'first.mp4')

  await panel().getByLabel('Captions').uncheck()
  const { path: noCaption } = await exportTo('no-caption.mp4')
  await panel().getByLabel('Captions').check()
  await panel().getByLabel('Speed label').uncheck()
  const { path: noSpeed } = await exportTo('no-speed.mp4')
  await panel().getByLabel('Speed label').check()

  const [caption = 0, sameSpeed = 1, middle = 1] = await difference(whole, noCaption, areas)
  const [sameCaption = 1, speed = 0, middleToo = 1] = await difference(whole, noSpeed, areas)
  for (const gone of [caption, speed]) expect(gone).toBeGreaterThan(0.03)
  for (const same of [sameSpeed, middle, sameCaption, middleToo]) expect(same).toBeLessThan(0.01)
})

test('the picture does not slide when the panels beside it have just closed', async () => {
  const places = (drawn: readonly Drawn[]) => drawn.map(({ label }) => [label?.left, label?.top])
  await chooseShot('Room')
  const { drawn } = await exportTo('room again.mp4')
  await inPanel('Close').click()
  await page.locator('#film').press('Escape')
  await expect(page.locator('#film')).toBeHidden()
  // The panels are there again, and the picture has moved to the middle of what they leave. The
  // recording plays on, so the shots begin later in it from now on.
  await page.waitForTimeout(1500)
  await openPanel()
  expect(places((await exportTo('room at once.mp4')).drawn)).toEqual(places(drawn))
  await chooseShot('Two seconds')
})

test('a video that cannot replace another file is kept under a free name', async () => {
  // A folder that is not empty stays where it is, as a file does that is open in a player.
  mkdirSync(join(videos, 'taken.mp4/inside'), { recursive: true })
  const why = 'taken.mp4 could not be replaced. It may be open in another program.'
  await exportTo('taken.mp4', { saved: `The video is saved as taken 2.mp4. ${why}` })
  expect((await read(join(videos, 'taken 2.mp4'))).times).toHaveLength(FRAMES)
  expect(readdirSync(videos).filter((name) => name.endsWith('.part'))).toEqual([])
})

test('the panel opens after the shot editor, whatever is pressed meanwhile', async () => {
  const editor = page.getByRole('complementary', { name: 'Shot editor' })
  await inPanel('Close').click()
  await expect(panel()).toBeHidden()
  // The editor closes first, and the picture goes dark for that.
  for (const key of ['e', 'Escape']) {
    await page.keyboard.press('e')
    await expect(editor).toBeVisible()
    await page.locator('#film').focus()
    await page.keyboard.press('x')
    await page.keyboard.press(key)
    await expect(panel()).toBeVisible()
    await expect(editor).toBeHidden()
    await expect(page.locator('#film')).toBeVisible()
    await inPanel('Close').click()
    await expect(page.locator('#film')).toHaveAttribute('data-state', 'playing')
  }
  expect(problems).toEqual([])
  await openPanelWithKey()
})

test('nothing begins when the panel is closed right after Export…', async () => {
  await page.evaluate(`(() => {
    const ask = VideoEncoder.isConfigSupported
    const isClosed = new Promise((resolve) => { window.answer = resolve })
    VideoEncoder.isConfigSupported = async (config) => {
      await isClosed
      VideoEncoder.isConfigSupported = ask
      return ask.call(VideoEncoder, config)
    }
  })()`)
  await app.evaluate(({ dialog }) => {
    dialog.showSaveDialog = () => {
      ;(globalThis as { wasAsked?: boolean }).wasAsked = true
      return Promise.resolve({ canceled: true, filePath: '' })
    }
  })
  await inPanel('Export…').click()
  await page.keyboard.press('Escape')
  await expect(panel()).toBeHidden()
  await page.evaluate('window.answer()')
  await expect(page.locator('#film')).toHaveAttribute('data-state', 'playing')
  await page.waitForTimeout(500)
  const wasAsked = await app.evaluate(() => (globalThis as { wasAsked?: boolean }).wasAsked)
  expect(wasAsked).toBeUndefined()
  await openPanelWithKey()
})

test('an export that is cancelled leaves no file', async () => {
  const path = await saveAs('cancelled.mp4')
  const before = readdirSync(videos)
  const drawn = await watchFrames()
  await inPanel('Export…').click()
  await expect.poll(async () => (await drawn()).length, { timeout: 100_000 }).toBeGreaterThan(3)
  // Something is there while it is written.
  expect(readdirSync(videos).length).toBeGreaterThan(before.length)
  // Nobody can change the film meanwhile. The bar is just before the panel, and the picture before it.
  const focused = () =>
    page.evaluate<string>(`(() => {
      const it = document.activeElement
      return it === document.body || it.closest('.export') ? '' : it.outerHTML.slice(0, 100)
    })()`)
  for (const key of ['Shift+Tab', 'Shift+Tab', 'Tab', 'Tab', 'Tab']) {
    await page.keyboard.press(key)
    expect(await focused()).toBe('')
  }
  for (const name of ['.bar .play', '.bar .shots button', '#stage']) {
    await page.locator(name).first().focus()
    expect(await focused()).toBe('')
  }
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

test('nothing is begun for a page that is gone when the file is chosen', async () => {
  const before = readdirSync(videos)
  await app.evaluate(({ dialog }) => {
    dialog.showSaveDialog = () =>
      new Promise((resolve) => {
        ;(globalThis as { answer?: (filePath: string) => void }).answer = (filePath) => {
          resolve({ canceled: false, filePath })
        }
      })
  })
  const answer = (path: string) =>
    app.evaluate((_, filePath) => {
      ;(globalThis as { answer?: (filePath: string) => void }).answer?.(filePath)
    }, path)
  await page.evaluate("void window.buildingSimulator.createVideo('Building')")
  await page.reload()
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  await answer(join(videos, 'gone.mp4'))
  // The new page can make one.
  await expect
    .poll(async () => {
      await saveAs('next.mp4')
      return page.evaluate<string | undefined>(`(async () => {
        const video = await window.buildingSimulator.createVideo('Building')
        await video?.discard()
        return video?.name
      })()`)
    })
    .toBe('next.mp4')
  expect(readdirSync(videos)).toEqual(before)
})

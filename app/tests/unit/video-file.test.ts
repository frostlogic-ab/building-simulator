import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { VideoFile } from '../../src/main/video-file'

/** Another program has the file, and nobody can give it another name. */
const held = vi.hoisted(() => ({ isHeld: false }))
vi.mock('node:fs/promises', async (original) => {
  const real = await original<typeof import('node:fs/promises')>()
  const rename: typeof real.rename = (from, to) =>
    held.isHeld ? Promise.reject(new Error('EBUSY')) : real.rename(from, to)
  return { ...real, rename }
})

describe('the file of a video', () => {
  let folder: string
  beforeEach(() => {
    folder = mkdtempSync(join(tmpdir(), 'bsim-video-'))
  })
  afterEach(() => {
    held.isHeld = false
    rmSync(folder, { recursive: true, force: true })
  })
  const bytes = (...values: number[]) => new Uint8Array(values)

  it('has its name only when it is whole', async () => {
    const path = join(folder, 'film.mp4')
    const video = await VideoFile.create(path)
    await video.write(bytes(1, 2, 3, 4), 0)
    // The beginning is written again at the end.
    await Promise.all([video.write(bytes(5), 4), video.write(bytes(9, 9), 0)])
    expect(existsSync(path)).toBe(false)
    expect(await video.finish()).toBe('film.mp4')
    expect(video.isOpen).toBe(false)
    expect([...readFileSync(path)]).toEqual([9, 9, 3, 4, 5])
    expect(readdirSync(folder)).toEqual(['film.mp4'])
  })

  it('leaves nothing when it is discarded, and keeps what was there before', async () => {
    writeFileSync(join(folder, 'film.mp4'), 'the last one')
    const video = await VideoFile.create(join(folder, 'film.mp4'))
    const written = video.write(bytes(1, 2, 3), 0)
    await video.discard()
    await video.discard()
    await written
    expect(readdirSync(folder)).toEqual(['film.mp4'])
    expect(readFileSync(join(folder, 'film.mp4'), 'utf8')).toBe('the last one')
    await expect(video.write(bytes(1), 0)).rejects.toThrow('not being written')
    await expect(video.finish()).rejects.toThrow('not being written')
  })

  it('is still there under another name when a file cannot be replaced', async () => {
    // Nothing can take the place of a folder that is not empty, on any system.
    mkdirSync(join(folder, 'film.mp4/inside'), { recursive: true })
    writeFileSync(join(folder, 'film 2.mp4'), 'the last one')
    const video = await VideoFile.create(join(folder, 'film.mp4'))
    await video.write(bytes(1, 2, 3), 0)
    const finished = video.finish()
    // The page is gone in the meantime. That is no reason to lose a video that is whole.
    await video.discard()
    expect(await finished).toBe('film 3.mp4')
    expect([...readFileSync(join(folder, 'film 3.mp4'))]).toEqual([1, 2, 3])
    expect(readFileSync(join(folder, 'film 2.mp4'), 'utf8')).toBe('the last one')
    expect(readdirSync(folder).toSorted()).toEqual(['film 2.mp4', 'film 3.mp4', 'film.mp4'])
  })

  it('is not lost when it can get no name at all, also not to the next export', async () => {
    const path = join(folder, 'film.mp4')
    const video = await VideoFile.create(path)
    await video.write(bytes(1, 2, 3), 0)
    held.isHeld = true
    await expect(video.finish()).rejects.toThrow('all of it is in film.mp4.part')
    held.isHeld = false
    await video.discard()
    expect([...readFileSync(join(folder, 'film.mp4.part'))]).toEqual([1, 2, 3])

    const cancelled = await VideoFile.create(path)
    await cancelled.discard()
    const next = await VideoFile.create(path)
    await next.write(bytes(4), 0)
    expect(await next.finish()).toBe('film.mp4')
    expect([...readFileSync(join(folder, 'film.mp4.part'))]).toEqual([1, 2, 3])
    expect(readdirSync(folder).toSorted()).toEqual(['film.mp4', 'film.mp4.part'])
  })

  it('gets its name as soon as it can', async () => {
    mkdirSync(join(folder, 'film.mp4/inside'), { recursive: true })
    const video = await VideoFile.create(join(folder, 'film.mp4'))
    const finished = video.finish()
    await wait(300)
    expect(video.isOpen).toBe(true)
    rmSync(join(folder, 'film.mp4'), { recursive: true })
    expect(await finished).toBe('film.mp4')
    expect(video.isOpen).toBe(false)
    expect(readdirSync(folder)).toEqual(['film.mp4'])
  })

  it('is open until nothing is left of it, for each one who discards it', async () => {
    const video = await VideoFile.create(join(folder, 'film.mp4'))
    const written = video.write(new Uint8Array(20_000_000), 0)
    void video.discard()
    expect(video.isOpen).toBe(true)
    await video.discard()
    expect(video.isOpen).toBe(false)
    expect(readdirSync(folder)).toEqual([])
    await written
  })

  it('gets the ending of a video when it has none', async () => {
    const video = await VideoFile.create(join(folder, 'film'))
    await video.finish()
    expect(readdirSync(folder)).toEqual(['film.mp4'])
  })
})

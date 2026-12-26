import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { VideoFile } from '../../src/main/video-file'

describe('the file of a video', () => {
  let folder: string
  beforeEach(() => {
    folder = mkdtempSync(join(tmpdir(), 'bsim-video-'))
  })
  afterEach(() => {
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
    await video.finish()
    expect(video.name).toBe('film.mp4')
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

  it('gets the ending of a video when it has none', async () => {
    const video = await VideoFile.create(join(folder, 'film'))
    await video.finish()
    expect(readdirSync(folder)).toEqual(['film.mp4'])
  })
})

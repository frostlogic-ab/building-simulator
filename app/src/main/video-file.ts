import { access, type FileHandle, open, rename, rm } from 'node:fs/promises'
import { basename, dirname, extname, join } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'

/** What a video is called until it is whole, so that nobody takes half of one for all of it. */
const UNFINISHED = '.part'
/** How often it is tried to give a video its name, and the milliseconds in between. */
const TRIES = 10
const PAUSE = 200

/**
 * A video that the page makes and that is written here, bit by bit. Only when it is whole does it get
 * its name, in the place of any file that had it before. Until then `discard` leaves nothing of it.
 */
export class VideoFile {
  readonly #path: string
  readonly #file: FileHandle
  /** What is being written now. The file can only be closed after that. */
  #writing: Promise<unknown> = Promise.resolve()
  /** Comes when it is finished or discarded. Without it, the video can still be written. */
  #ended: Promise<void> | undefined
  #isOpen = true

  private constructor(path: string, file: FileHandle) {
    this.#path = path
    this.#file = file
  }

  /** Begins a video that will be at `path`. */
  static async create(path: string): Promise<VideoFile> {
    const whole = extname(path) === '' ? `${path}.mp4` : path
    return new VideoFile(whole, await open(whole + UNFINISHED, 'w'))
  }

  get name(): string {
    return basename(this.#path)
  }

  /** Whether something of it is still to be written, moved or removed. */
  get isOpen(): boolean {
    return this.#isOpen
  }

  /** Puts `bytes` at this place in the video. */
  async write(bytes: Uint8Array, position: number): Promise<void> {
    if (this.#ended) throw new Error('The video is not being written any more.')
    const written = this.#writing.then(() => this.#writeAll(bytes, position))
    this.#writing = written.catch(() => undefined)
    await written
  }

  /**
   * The video is whole. Gives the name that it has now. It is another one when the file that had its
   * name before cannot be replaced, for example because it is open in a player.
   */
  async finish(): Promise<string> {
    if (this.#ended) throw new Error('The video is not being written any more.')
    const kept = this.#keep()
    this.#ended = kept.then(
      () => undefined,
      () => undefined,
    )
    return kept
  }

  /**
   * Nobody wants the video any more. A file that had its name before stays as it was, and so does a
   * video that is whole. It comes when nothing is left to be done, also when it is called again.
   */
  discard(): Promise<void> {
    this.#ended ??= this.#remove()
    return this.#ended
  }

  async #keep(): Promise<string> {
    try {
      try {
        await this.#writing
        await this.#file.close()
      } catch (error) {
        // The end of it may be missing.
        await rm(this.#path + UNFINISHED, { force: true })
        throw error
      }
      return await this.#giveName()
    } finally {
      this.#isOpen = false
    }
  }

  async #remove(): Promise<void> {
    try {
      await this.#writing
      await this.#file.close().catch(() => undefined)
      // A virus scanner may still look at it.
      await rm(this.#path + UNFINISHED, { force: true, maxRetries: 10, retryDelay: 100 })
    } finally {
      this.#isOpen = false
    }
  }

  /** It may have taken hours to make the video, so it is never removed here. */
  async #giveName(): Promise<string> {
    const unfinished = this.#path + UNFINISHED
    for (let attempt = 1; attempt <= TRIES; attempt++) {
      try {
        await rename(unfinished, this.#path)
        return this.name
      } catch {
        // A virus scanner lets go of a file soon, and a player only when it is closed.
        if (attempt < TRIES) await wait(PAUSE)
      }
    }
    const free = await this.#freePath()
    try {
      await rename(unfinished, free)
      return basename(free)
    } catch (error) {
      throw new Error(`all of it is in ${basename(unfinished)}, which could not get another name`, {
        cause: error,
      })
    }
  }

  /** The same name with a number that no file has yet. */
  async #freePath(): Promise<string> {
    const ending = extname(this.#path)
    const start = join(dirname(this.#path), basename(this.#path, ending))
    for (let number = 2; ; number++) {
      const path = `${start} ${String(number)}${ending}`
      const isTaken = await access(path).then(
        () => true,
        () => false,
      )
      if (!isTaken) return path
    }
  }

  async #writeAll(bytes: Uint8Array, position: number): Promise<void> {
    // One call may write less than all.
    for (let done = 0; done < bytes.length;) {
      const { bytesWritten } = await this.#file.write(
        bytes,
        done,
        bytes.length - done,
        position + done,
      )
      done += bytesWritten
    }
  }
}

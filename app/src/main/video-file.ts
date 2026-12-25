import { type FileHandle, open, rename, rm } from 'node:fs/promises'
import { basename, extname } from 'node:path'

/** What a video is called until it is whole, so that nobody takes half of one for all of it. */
const UNFINISHED = '.part'

/**
 * A video that the page makes and that is written here, bit by bit. Only when it is whole does it get
 * its name, in the place of any file that had it before. Until then `discard` leaves nothing of it.
 */
export class VideoFile {
  readonly #path: string
  readonly #file: FileHandle
  /** What is being written now. The file can only be closed after that. */
  #writing: Promise<unknown> = Promise.resolve()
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

  /** Whether it is neither finished nor discarded. */
  get isOpen(): boolean {
    return this.#isOpen
  }

  /** Puts `bytes` at this place in the video. */
  async write(bytes: Uint8Array, position: number): Promise<void> {
    if (!this.#isOpen) throw new Error('The video is not being written any more.')
    const written = this.#writing.then(() => this.#writeAll(bytes, position))
    this.#writing = written.catch(() => undefined)
    await written
  }

  /** The video is whole. */
  async finish(): Promise<void> {
    if (!this.#isOpen) throw new Error('The video is not being written any more.')
    await this.#close()
    try {
      await rename(this.#path + UNFINISHED, this.#path)
    } catch (error) {
      await rm(this.#path + UNFINISHED, { force: true })
      throw error
    }
  }

  /** Nobody wants the video any more. A file that had its name before stays as it was. */
  async discard(): Promise<void> {
    if (!this.#isOpen) return
    await this.#close()
    // A virus scanner may still look at it.
    await rm(this.#path + UNFINISHED, { force: true, maxRetries: 10, retryDelay: 100 })
  }

  async #close(): Promise<void> {
    this.#isOpen = false
    await this.#writing
    await this.#file.close()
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

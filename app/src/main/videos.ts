import { join } from 'node:path'
import {
  app,
  type BrowserWindow,
  dialog,
  ipcMain,
  powerSaveBlocker,
  type WebContents,
} from 'electron'
import { fileName } from './files'
import { VideoFile } from './video-file'

/**
 * Writes the videos that the page makes, one at a time, because the page has no access to files. It
 * only learns the name of the file, and can only write in the one that the user has chosen.
 */
export class Videos {
  readonly #window: () => BrowserWindow | undefined
  #video: VideoFile | undefined
  #isAsking = false
  /** Of the window that draws the video. */
  #rest: (() => void) | undefined

  constructor(window: () => BrowserWindow | undefined) {
    this.#window = window
    ipcMain.handle('video:create', (_, name: unknown) => this.#create(String(name)))
    ipcMain.handle('video:write', (_, bytes: unknown, position: unknown) => {
      if (!(bytes instanceof Uint8Array) || typeof position !== 'number') {
        throw new TypeError('A video is written with bytes at a place.')
      }
      return this.#open.write(bytes, position)
    })
    ipcMain.handle('video:finish', () => this.#finish())
    ipcMain.handle('video:discard', () => this.#discard())
  }

  /** Whether one is being written. */
  get isWriting(): boolean {
    return this.#video?.isOpen ?? false
  }

  /** Leaves nothing of a video that is not whole. The app can close after it, whatever came of it. */
  async discard(): Promise<void> {
    await this.#discard().catch((error: unknown) => {
      console.error('Part of a video could not be removed:', error)
    })
  }

  async #discard(): Promise<void> {
    this.#rest?.()
    await this.#video?.discard()
  }

  get #open(): VideoFile {
    if (!this.#video) throw new Error('No video is being written.')
    return this.#video
  }

  /** Asks the user where to save a video, and begins it. Gives its name, or `null` without one. */
  async #create(suggestedName: string): Promise<string | null> {
    const window = this.#window()
    if (!window || this.isWriting || this.#isAsking) return null
    this.#isAsking = true
    // Also while the user is asked, because the page can be loaded again meanwhile.
    const page = watch(window.webContents, () => void this.discard())
    try {
      const { filePath } = await dialog.showSaveDialog(window, {
        title: 'Export a video',
        defaultPath: join(app.getPath('videos'), `${fileName(suggestedName)}.mp4`),
        filters: [{ name: 'MP4 video', extensions: ['mp4'] }],
      })
      if (!filePath || page.isGone()) return null
      this.#video = await VideoFile.create(filePath)
      if (page.isGone()) {
        await this.discard()
        return null
      }
      this.#stayAwake(window.webContents, page.leave)
      return this.#video.name
    } finally {
      this.#isAsking = false
      if (!this.#rest) page.leave()
    }
  }

  async #finish(): Promise<string> {
    try {
      return await this.#open.finish()
    } finally {
      this.#rest?.()
    }
  }

  /**
   * The page draws the video frame by frame, also when nobody can see its window, and the computer
   * does not go to sleep. `rested` is called when that is over.
   */
  #stayAwake(page: WebContents, rested: () => void): void {
    const blocker = powerSaveBlocker.start('prevent-app-suspension')
    page.setBackgroundThrottling(false)
    this.#rest = () => {
      this.#rest = undefined
      powerSaveBlocker.stop(blocker)
      if (!page.isDestroyed()) page.setBackgroundThrottling(true)
      rested()
    }
  }
}

/** Calls `gone` when the page is, because nobody can finish its video then. `leave` ends that. */
function watch(page: WebContents, gone: () => void): { isGone: () => boolean; leave: () => void } {
  let isGone = false
  const hear = () => {
    isGone = true
    gone()
  }
  page.on('did-navigate', hear)
  page.on('render-process-gone', hear)
  page.on('destroyed', hear)
  return {
    isGone: () => isGone,
    leave: () => {
      if (page.isDestroyed()) return
      page.off('did-navigate', hear)
      page.off('render-process-gone', hear)
      page.off('destroyed', hear)
    },
  }
}

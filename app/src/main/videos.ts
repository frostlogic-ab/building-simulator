import { join } from 'node:path'
import { app, type BrowserWindow, dialog, ipcMain, powerSaveBlocker } from 'electron'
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
    try {
      const { filePath } = await dialog.showSaveDialog(window, {
        title: 'Export a video',
        defaultPath: join(app.getPath('videos'), `${fileName(suggestedName)}.mp4`),
        filters: [{ name: 'MP4 video', extensions: ['mp4'] }],
      })
      if (!filePath || window.isDestroyed()) return null
      this.#video = await VideoFile.create(filePath)
      if (window.isDestroyed()) {
        await this.discard()
        return null
      }
      this.#stayAwake(window)
      return this.#video.name
    } finally {
      this.#isAsking = false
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
   * does not go to sleep. When the page is gone, nobody can finish the video any more.
   */
  #stayAwake({ webContents }: BrowserWindow): void {
    const blocker = powerSaveBlocker.start('prevent-app-suspension')
    webContents.setBackgroundThrottling(false)
    const gone = () => void this.discard()
    webContents.on('did-navigate', gone)
    webContents.on('render-process-gone', gone)
    webContents.on('destroyed', gone)
    this.#rest = () => {
      this.#rest = undefined
      powerSaveBlocker.stop(blocker)
      if (webContents.isDestroyed()) return
      webContents.setBackgroundThrottling(true)
      webContents.off('did-navigate', gone)
      webContents.off('render-process-gone', gone)
      webContents.off('destroyed', gone)
    }
  }
}

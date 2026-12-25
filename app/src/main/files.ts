import { existsSync } from 'node:fs'
import { copyFile, mkdir, mkdtemp, rm, rmdir } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { dialog, type BrowserWindow, type MessageBoxOptions } from 'electron'
import type { CoreAddress } from '../preload/api'
import type { ChosenOptions } from '../shared/start-api'
import { withCore, type CoreLink } from './core-link'
import type { Copied } from './templates'

const MOMENT_FILES = [{ name: 'Saved moments', extensions: ['json'] }]

/** The building that the app runs, as far as its files matter. */
export interface OpenBuilding {
  /** The folder that it is saved in. `undefined` when no building is open. */
  readonly folder: string | undefined
  /** Where its core is. `null` when it does not run. */
  readonly core: () => Promise<CoreAddress | null>
  /** Whether the BMS has settings that are not in the folder. */
  readonly hasUnsavedSettings: () => boolean
  /** Puts what the BMS has stored in the folder, with its settings if `settings` is set. */
  readonly saveBms: (settings: boolean) => Promise<void>
  /** Fails with the reason if this building, or this moment of it, cannot run. */
  readonly check: (folder: string, moment?: string) => Promise<void>
  /**
   * Runs this building in the place of the one that is open, whose state is kept. Without a folder,
   * no building is open after that.
   */
  readonly change: (folder?: string, moment?: string) => Promise<void>
  /** Goes on in another folder, where the core has saved the building already. */
  readonly moveTo: (folder: string) => Promise<void>
  /** Whether this building was open before. */
  readonly isKnown: (folder: string) => boolean
  /** The saved moment at which it was left, if there is one. */
  readonly stateOf: (folder: string) => string | undefined
  /** Makes a building from this template, in a folder of its own. */
  readonly copyTemplate: (template: string, options: ChosenOptions) => Promise<Copied>
}

/** What the File menu and the start page do. */
export class Files {
  readonly #building: OpenBuilding
  readonly #window: () => BrowserWindow | undefined
  readonly #ownFolder: string
  readonly #showProblem: (message: string, detail: string) => void
  /** One at a time: each may ask something. */
  #isBusy = false

  /** `ownFolder` is where the user finds their buildings, unless they choose another place. */
  constructor(
    building: OpenBuilding,
    window: () => BrowserWindow | undefined,
    ownFolder: string,
    showProblem: (message: string, detail: string) => void,
  ) {
    this.#building = building
    this.#window = window
    this.#ownFolder = ownFolder
    this.#showProblem = showProblem
  }

  /** Opens another building, which begins from its start. */
  open(): Promise<void> {
    return this.#run('The building was not opened', async (window) => {
      const { filePaths } = await withFolder(this.#ownFolder, () =>
        dialog.showOpenDialog(window, {
          title: 'Open the folder of a building',
          defaultPath: this.#ownFolder,
          properties: ['openDirectory'],
        }),
      )
      const [folder] = filePaths
      if (!folder) return
      if (!isBuilding(folder)) {
        throw new Error(`There is no building in ${folder}. Its folder has a file building.json.`)
      }
      await this.#building.check(folder)
      if (await this.#mayLoseChanges(window)) await this.#building.change(folder)
    })
  }

  /** Opens a building that was open before, as it was when it was left. */
  openRecent(folder: string): Promise<void> {
    return this.#run('The building was not opened', async (window) => {
      if (folder === this.#building.folder) return
      if (!this.#building.isKnown(folder)) throw new Error(`${folder} was not open before.`)
      const { state, problem } = await this.#usableState(folder)
      if (!(await this.#mayLoseChanges(window))) return
      await this.#building.change(folder, state)
      if (problem !== undefined) this.#showProblem('The building begins from its start', problem)
    })
  }

  /** Makes a building from a template, and opens it. */
  startFromTemplate(template: string, options: ChosenOptions): Promise<void> {
    return this.#run('The building was not made', async (window) => {
      if (!(await this.#mayLoseChanges(window))) return
      const { folder, moment } = await this.#building.copyTemplate(template, options)
      await this.#building.change(folder, moment ?? undefined)
    })
  }

  /** Closes the building, and goes to the start page. */
  close(): Promise<void> {
    return this.#run('The building was not closed', async (window) => {
      if (!this.#building.folder) return
      if (await this.#mayLoseChanges(window)) await this.#building.change()
    })
  }

  /** Saves the building as a template of the user. Gives the reason when it could not. */
  async saveAsTemplate(name: string): Promise<string | null> {
    const window = this.#window()
    if (!window || this.#isBusy) return 'Something else is being saved or opened.'
    this.#isBusy = true
    try {
      await this.#withCore(async (core) => {
        if (this.#building.hasUnsavedSettings()) {
          const answer = await ask(window, {
            message: 'Save the building first?',
            detail:
              'The settings of the BMS have changes that are not saved. The template gets the settings that are saved.',
            buttons: ['Save Building', 'Leave Them Out'],
          })
          if (answer === 0) await this.#save(core)
        }
        await core.send({ type: 'save-as-template', name })
      })
      return null
    } catch (error) {
      return reasonOf(error)
    } finally {
      this.#isBusy = false
    }
  }

  save(): Promise<void> {
    return this.#run('The building was not saved', () => this.#withCore((core) => this.#save(core)))
  }

  /** Saves the building in a new folder. The app goes on with that one. */
  saveAs(): Promise<void> {
    return this.#run('The building was not saved', (window) =>
      this.#withCore(async (core) => {
        const { filePath } = await withFolder(this.#ownFolder, () =>
          dialog.showSaveDialog(window, {
            title: 'Save the building in a new folder',
            defaultPath: join(this.#ownFolder, fileName(core.name)),
            buttonLabel: 'Save',
            properties: ['createDirectory'],
          }),
        )
        if (!filePath) return
        if (filePath === this.#building.folder) {
          await this.#save(core)
          return
        }
        await core.send({ type: 'save-as', folder: filePath })
        await this.#building.moveTo(filePath)
      }),
    )
  }

  /** Saves the state of the building as it is when the user asks for it. */
  saveMoment(): Promise<void> {
    return this.#run('The moment was not saved', async (window) => {
      const temporary = await mkdtemp(join(tmpdir(), 'building-simulator-moment-'))
      try {
        // Time goes on while the user chooses a name, so the file is written first.
        const file = join(temporary, 'moment.json')
        await this.#withCore(async (core) => {
          await core.send({ type: 'save-moment', file })
          await this.#keepMoment(window, file, core)
        })
      } finally {
        await rm(temporary, { recursive: true, force: true, maxRetries: 5 })
      }
    })
  }

  /** Goes on from a saved moment. It is next to its building, or belongs to the one that is open. */
  openMoment(): Promise<void> {
    return this.#run('The moment was not opened', async (window) => {
      const open = this.#folder
      const { filePaths } = await dialog.showOpenDialog(window, {
        title: 'Open a saved moment',
        defaultPath: existingFolder(join(open, 'moments'), open),
        filters: MOMENT_FILES,
        properties: ['openFile'],
      })
      const [moment] = filePaths
      if (!moment) return
      const near = [dirname(moment), dirname(dirname(moment))].find(isBuilding)
      const folder = near ?? open
      await this.#building.check(folder, moment)
      if (await this.#mayLoseChanges(window)) await this.#building.change(folder, moment)
    })
  }

  /** Whether the app may close. It asks what to do with changes that are not saved. */
  async mayClose(window: BrowserWindow): Promise<boolean> {
    try {
      return await this.#mayLoseChanges(window)
    } catch (error) {
      // Nobody should be stuck with a building that cannot be saved.
      const answer = await ask(window, {
        message: 'The building was not saved',
        detail: `${reasonOf(error)} Its changes are lost if you close the app now.`,
        buttons: ['Go Back', 'Close Anyway'],
        cancelId: 0,
      })
      return answer === 1
    }
  }

  /** Does `task`, and tells the user with `message` when it fails. */
  async #run(message: string, task: (window: BrowserWindow) => Promise<void>): Promise<void> {
    const window = this.#window()
    if (!window || this.#isBusy) return
    this.#isBusy = true
    try {
      await task(window)
    } catch (error) {
      this.#showProblem(message, reasonOf(error))
    } finally {
      this.#isBusy = false
    }
  }

  /** The folder of the building that is open. */
  get #folder(): string {
    const { folder } = this.#building
    if (!folder) throw new Error('No building is open.')
    return folder
  }

  /**
   * The state at which this building was left, unless it cannot go on from that. `problem` then says
   * why. It fails when the building cannot run at all.
   */
  async #usableState(folder: string): Promise<{ state?: string; problem?: string }> {
    const state = this.#building.stateOf(folder)
    if (state === undefined) {
      await this.#building.check(folder)
      return {}
    }
    try {
      await this.#building.check(folder, state)
      return { state }
    } catch (error) {
      await this.#building.check(folder)
      return { problem: reasonOf(error) }
    }
  }

  async #withCore<Result>(task: (core: CoreLink) => Promise<Result>): Promise<Result> {
    const address = await this.#building.core()
    if (!address) throw new Error('The building does not run.')
    return withCore(address, task)
  }

  async #save(core: CoreLink): Promise<void> {
    await core.send({ type: 'save' })
    await this.#building.saveBms(true)
  }

  async #keepMoment(window: BrowserWindow, file: string, core: CoreLink): Promise<void> {
    const moments = join(this.#folder, 'moments')
    // For example `2026-01-12 12.30.json`, because Windows allows no colon.
    const name = core.time.slice(0, 16).replace('T', ' ').replace(':', '.')
    const chosen = await withFolder(moments, async () => {
      const { filePath } = await dialog.showSaveDialog(window, {
        title: 'Save this moment',
        defaultPath: join(moments, `${name}.json`),
        filters: MOMENT_FILES,
      })
      if (!filePath) return false
      if (this.#hasChanges(core)) {
        const answer = await ask(window, {
          message: 'Save the building too?',
          detail:
            'It has changes that are not saved. Without them, the parts that you changed do not match this moment, and start from normal values when you open it.',
          buttons: ['Save Building', 'Only the Moment', 'Cancel'],
        })
        if (answer === 2) return false
        if (answer === 0) await this.#save(core)
      }
      await copyFile(file, filePath)
      return true
    })
    // The trends up to this moment belong to it.
    if (chosen) await this.#building.saveBms(false)
  }

  #hasChanges(core: CoreLink): boolean {
    return core.hasUnsavedChanges || this.#building.hasUnsavedSettings()
  }

  /** Whether the building may go. Its changes are then saved, or the user does not want them. */
  async #mayLoseChanges(window: BrowserWindow): Promise<boolean> {
    // A building that has stopped has nothing left to save.
    const address = await this.#building.core()
    if (!address) return true
    return withCore(address, async (core) => {
      if (!this.#hasChanges(core)) return true
      const answer = await ask(window, {
        message: `Save the changes to ${core.name}?`,
        detail: 'They are lost if you do not save them.',
        buttons: ['Save', 'Don’t Save', 'Cancel'],
      })
      if (answer === 0) await this.#save(core)
      return answer !== 2
    })
  }
}

/** The number of the button. The first is the usual answer, and the last one cancels if nothing else is said. */
async function ask(
  window: BrowserWindow,
  question: Pick<MessageBoxOptions, 'message' | 'detail' | 'cancelId'> & { buttons: string[] },
): Promise<number> {
  const { response } = await dialog.showMessageBox(window, {
    type: 'question',
    defaultId: 0,
    cancelId: question.buttons.length - 1,
    ...question,
    noLink: true,
  })
  return response
}

/** Makes `folder` for as long as `task` takes, because a dialog cannot begin in one that is missing. */
async function withFolder<Result>(folder: string, task: () => Promise<Result>): Promise<Result> {
  const isNew = !existsSync(folder)
  if (isNew) await mkdir(folder, { recursive: true })
  try {
    return await task()
  } finally {
    // This fails when there is something in it, which is then to stay.
    if (isNew) await rmdir(folder).catch(() => undefined)
  }
}

export function isBuilding(folder: string): boolean {
  return existsSync(join(folder, 'building.json'))
}

function existingFolder(wanted: string, otherwise: string): string {
  return existsSync(wanted) ? wanted : otherwise
}

/** The name of a building as the name of a folder, without what Windows does not allow. */
export function fileName(name: string): string {
  // eslint-disable-next-line no-control-regex -- those are exactly the signs to leave out
  const allowed = name.replace(/[<>:"/\\|?*\u0000-\u001f]/g, ' ').replace(/\s+/g, ' ')
  return allowed.trim().replace(/\.+$/, '') || 'Building'
}

const reasonOf = (error: unknown) => (error instanceof Error ? error.message : String(error))

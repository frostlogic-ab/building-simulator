import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { basename, dirname, join } from 'node:path'
import type { BuildingSummary, RecentBuilding } from '../shared/start-api'

/** More would not be recent. */
const MOST = 12

/** What is stored of a building. The rest is read from its folder, where it can change. */
interface Entry {
  folder: string
  /** When it was opened last, in the time of the computer. */
  openedAt: string
  /** The simulated time at which it was left. */
  leftAt?: string
}

/**
 * The buildings that were open lately, and how each was when it was left. They are in `folder`, away
 * from the buildings, because this is about the user of this computer.
 */
export class Recent {
  readonly #folder: string

  constructor(folder: string) {
    this.#folder = folder
  }

  /** Those that are still there, with the last one first. */
  all(): RecentBuilding[] {
    return this.#entries().flatMap(({ folder, openedAt, leftAt }) => {
      const building = summaryOf(folder)
      if (!building) return []
      return [
        { ...building, folder, folderName: basename(folder), openedAt, leftAt: leftAt ?? null },
      ]
    })
  }

  has(folder: string): boolean {
    return this.#entries().some((it) => it.folder === folder)
  }

  /** The building in `folder` is open now. */
  opened(folder: string, now = new Date()): void {
    const entries = this.#entries()
    const before = entries.find((it) => it.folder === folder)
    const others = entries.filter((it) => it !== before)
    const all = [{ ...before, folder, openedAt: now.toISOString() }, ...others]
    for (const old of all.slice(MOST)) rmSync(this.#stateFile(old.folder), { force: true })
    this.#store(all.slice(0, MOST))
  }

  /** Where to keep how the building is when it is left. Its folder exists. */
  newState(folder: string): string {
    const file = this.#stateFile(folder)
    mkdirSync(dirname(file), { recursive: true })
    return file
  }

  /** The state is in its file now. `time` is the simulated time in it. */
  left(folder: string, time: string): void {
    this.#store(this.#entries().map((it) => (it.folder === folder ? { ...it, leftAt: time } : it)))
  }

  /** The saved moment to go on from, if the building was left at one. */
  stateOf(folder: string): string | undefined {
    const file = this.#stateFile(folder)
    return existsSync(file) ? file : undefined
  }

  #stateFile(folder: string): string {
    const id = createHash('sha256').update(folder).digest('hex').slice(0, 16)
    return join(this.#folder, 'states', `${id}.json`)
  }

  get #file(): string {
    return join(this.#folder, 'recent.json')
  }

  /** Read each time, because another window of the app may have written it. */
  #entries(): Entry[] {
    const stored = readJson(this.#file)
    return Array.isArray(stored) ? stored.filter(isEntry) : []
  }

  #store(entries: Entry[]): void {
    mkdirSync(this.#folder, { recursive: true })
    // Whoever reads it at the same time gets the old one or the new one, and never half of it.
    const unfinished = `${this.#file}.new`
    writeFileSync(unfinished, JSON.stringify(entries, null, 2))
    renameSync(unfinished, this.#file)
  }
}

function isEntry(it: unknown): it is Entry {
  if (typeof it !== 'object' || it === null) return false
  const { folder, openedAt, leftAt } = it as Partial<Record<keyof Entry, unknown>>
  const isTime = leftAt === undefined || typeof leftAt === 'string'
  return typeof folder === 'string' && typeof openedAt === 'string' && isTime
}

/** What a building is called and where it stands. `undefined` when there is none in `folder`. */
export function summaryOf(folder: string): BuildingSummary | undefined {
  const building = readJson(join(folder, 'building.json')) as {
    name?: unknown
    location?: { source?: unknown } | null
    template?: { id?: unknown } | null
  } | null
  if (typeof building?.name !== 'string') return undefined
  // The place of a template is its source.
  const place = building.location?.source
  const template = building.template?.id
  return {
    name: building.name,
    place: typeof place === 'string' ? place : null,
    template: typeof template === 'string' ? template : null,
  }
}

/** `null` when the file is missing or damaged. */
function readJson(file: string): unknown {
  try {
    return JSON.parse(readFileSync(file, 'utf8'))
  } catch {
    return null
  }
}

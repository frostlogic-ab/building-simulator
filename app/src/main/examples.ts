import { execFile } from 'node:child_process'
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { basename, dirname, join } from 'node:path'
import { promisify } from 'node:util'

/** The folder of each type of equipment somewhere in `folder`, by its id, which is its name. */
function foldersIn(folder: string): Map<string, string> {
  if (!existsSync(folder)) return new Map()
  const files = readdirSync(folder, { recursive: true, encoding: 'utf8' })
  const types = files
    .filter((file) => basename(file) === 'equipment.json')
    .map((file) => dirname(join(folder, file)))
  // Python before C, for those who do not know yet.
  return new Map(
    types.map((it) => [basename(it), it] as const).sort(([a], [b]) => b.localeCompare(a)),
  )
}

/** The text of the `equipment.json` of each example in `folder`, by the id of the type. */
export const examplesIn = (folder: string): Record<string, string> =>
  Object.fromEntries(
    [...foldersIn(folder)].map(([id, it]) => [
      id,
      readFileSync(join(it, 'equipment.json'), 'utf8'),
    ]),
  )

/**
 * Copies the example `id` in `folder` to the user's own equipment. `core` does it, because it knows
 * where that is. The error says why it could not.
 */
export async function copyExample(core: string, folder: string, id: string): Promise<void> {
  const example = foldersIn(folder).get(id)
  if (example === undefined) throw new Error(`There is no example ${id}.`)
  try {
    await promisify(execFile)(core, ['copy-equipment', example], { windowsHide: true })
  } catch (error) {
    const { stderr = '' } = error as { stderr?: string }
    throw stderr.trim() ? new Error(stderr.trim(), { cause: error }) : error
  }
}

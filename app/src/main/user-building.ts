import { cpSync, existsSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { join, relative } from 'node:path'

/**
 * Keeps a copy of a packed building in the user's own folder, where it can be changed. An update of
 * the app also updates the copy, unless the user has changed it.
 *
 * `original` is a second copy that nobody changes. It tells what the user's own was made from.
 */
export function keepOwnCopy(packed: string, own: string, original: string): void {
  if (!existsSync(original)) {
    // Nothing that is there already is ours to replace.
    cpSync(packed, own, { recursive: true, force: false })
    cpSync(packed, original, { recursive: true })
    return
  }
  const before = filesIn(original)
  const now = filesIn(packed)
  const isUpdate =
    before.length !== now.length ||
    before.some((file) => !isSame(join(original, file), join(packed, file)))
  if (!isUpdate) return

  // A file may already be the new one, when an earlier update was interrupted.
  const isUntouched = [...new Set([...before, ...now])].every(
    (file) =>
      isSame(join(own, file), join(original, file)) || isSame(join(own, file), join(packed, file)),
  )
  if (!isUntouched) return

  for (const file of before) if (!now.includes(file)) rmSync(join(own, file), { force: true })
  cpSync(packed, own, { recursive: true })
  rmSync(original, { recursive: true })
  cpSync(packed, original, { recursive: true })
}

function filesIn(folder: string): string[] {
  return readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => relative(folder, join(entry.parentPath, entry.name)))
}

/** Whether both files have the same content, or both are missing. */
function isSame(a: string, b: string): boolean {
  if (!existsSync(a) || !existsSync(b)) return existsSync(a) === existsSync(b)
  return readFileSync(a).equals(readFileSync(b))
}

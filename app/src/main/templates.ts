import { execFile } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { extname, join } from 'node:path'
import { promisify } from 'node:util'
import type { TemplateInfo } from '../shared/api'
import type { ChosenOptions, Template } from '../shared/start-api'

/** A list of templates has their options, and stays far below this. In bytes. */
const LONGEST_ANSWER = 16 * 1024 * 1024

const PICTURES: Partial<Record<string, string>> = {
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.png': 'image/png',
  '.webp': 'image/webp',
}

/** A building that was just made from a template. */
export interface Copied {
  readonly folder: string
  /** The saved moment to open it from. */
  readonly moment: string | null
}

/**
 * The templates in `folder` and the user's own ones. `core` finds them, because it also copies them
 * and knows what can be chosen. The error says why it could not.
 */
export async function templatesIn(
  core: string,
  folder: string,
): Promise<{ templates: Template[]; problems: string[] }> {
  const found = (await ask(core, ['templates', '--templates', folder])) as {
    templates: TemplateInfo[]
    problems: string[]
  }
  const templates = found.templates.map((it) => ({ ...it, picture: pictureAt(it.picture) }))
  return { templates, problems: found.problems }
}

/** Makes a building in the folder `to`, which must be new. The error says why it could not. */
export async function copyTemplate(
  core: string,
  folder: string,
  template: string,
  options: ChosenOptions,
  to: string,
): Promise<Copied> {
  const chosen = `--options=${JSON.stringify(options)}`
  return (await ask(core, [
    'copy-template',
    '--templates',
    folder,
    chosen,
    '--',
    template,
    to,
  ])) as Copied
}

/** A name for the folder of a new building in `parent`: `name`, with a number if it is taken. */
export function freeFolder(parent: string, name: string): string {
  for (let number = 1; ; number += 1) {
    const folder = join(parent, number === 1 ? name : `${name} ${String(number)}`)
    if (!existsSync(folder)) return folder
  }
}

/** What the building will be called: the first text that is asked for, or the name of the template. */
export function nameOfCopy({ name, options }: Template, chosen: ChosenOptions): string {
  for (const { id, kind } of options) {
    if (kind.type !== 'text') continue
    const text = chosen[id]
    return typeof text === 'string' ? text : kind.default
  }
  return name
}

/** The page cannot read files, so it gets the picture itself. */
function pictureAt(path: string | null): string | null {
  const type = path && PICTURES[extname(path).toLowerCase()]
  if (!type || !existsSync(path)) return null
  return `data:${type};base64,${readFileSync(path).toString('base64')}`
}

async function ask(core: string, options: readonly string[]): Promise<unknown> {
  if (!existsSync(core)) throw new Error(`${core} is missing.`)
  try {
    const { stdout } = await promisify(execFile)(core, options, {
      windowsHide: true,
      maxBuffer: LONGEST_ANSWER,
    })
    return JSON.parse(stdout)
  } catch (error) {
    const { stderr = '' } = error as { stderr?: string }
    throw stderr.trim() ? new Error(stderr.trim(), { cause: error }) : error
  }
}

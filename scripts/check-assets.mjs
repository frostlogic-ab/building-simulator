// Checks that every file in assets/ has a row in assets/CREDITS.md with a source and a licence that
// allows it in the program and in marketing videos.
//
// Weather data may ask for credit instead, if CREDITS.md gives it. The file says itself which licence
// it has and what to write, in lines such as `# credit: Weather data from …`.
//
//   node scripts/check-assets.mjs            checks assets/
//   node scripts/check-assets.mjs FOLDER     checks another folder

import { readdirSync, readFileSync } from 'node:fs'
import { join, relative, resolve, sep } from 'node:path'

const CREDITS = 'CREDITS.md'
const COLUMNS = ['What', 'Used for', 'Licence', 'Source']

const FREE_LICENCE = /^(CC0([ -]1\.0)?|own work)$/i
const FONT_LICENCE = /^(OFL|SIL Open Font License)([ -]1\.1)?$/i
// The font licence asks that its text is kept with the font, so that file may have it too.
const FONT_FILE = /(\.(ttf|otf|woff2?)|(^|\/)(OFL|LICENSE)\.txt)$/i

const CREDIT_LICENCE = /^CC BY 4\.0( SE)?$/i
const WEATHER_FILE = /^weather\/[^/]+\.csv$/

// Files that the operating system makes. Git ignores them too.
const SYSTEM_FILES = new Set(['.DS_Store', 'Thumbs.db'])

const folder = resolve(process.argv[2] ?? join(import.meta.dirname, '..', 'assets'))

const files = readdirSync(folder, { recursive: true, withFileTypes: true })
  .filter((entry) => !entry.isDirectory() && !SYSTEM_FILES.has(entry.name))
  .map((entry) => relative(folder, join(entry.parentPath, entry.name)).split(sep).join('/'))
  .filter((file) => file !== CREDITS)

const problems = []
const credited = new Set()

const credits = readFileSync(join(folder, CREDITS), 'utf8')
for (const row of readCredits(credits)) {
  const named = [...row.What.matchAll(/`([^`]+)`/g)].map((match) => match[1])
  if (named.length === 0) problems.push(`The row "${row.What}" names no file in backticks.`)

  for (const file of named) {
    if (credited.has(file)) problems.push(`${file} is in the table more than once.`)
    credited.add(file)

    if (!files.includes(file)) problems.push(`${file} is in the table, but there is no such file.`)
    if (row.Source === '') problems.push(`${file} has no source.`)
    if (FONT_LICENCE.test(row.Licence)) {
      if (!FONT_FILE.test(file)) problems.push(`${file} is not a font, so it cannot be OFL.`)
    } else if (CREDIT_LICENCE.test(row.Licence) && WEATHER_FILE.test(file)) {
      if (files.includes(file)) problems.push(...missingCredit(file, row.Licence))
    } else if (!FREE_LICENCE.test(row.Licence)) {
      problems.push(`${file} has the licence "${row.Licence}", which is not accepted.`)
    }
  }
}

for (const file of files) {
  if (!credited.has(file)) problems.push(`${file} has no row in the table.`)
}

if (problems.length > 0) {
  console.error(`Problems with ${join(folder, CREDITS)}:`)
  for (const problem of problems) console.error(`- ${problem}`)
  console.error(
    'Accepted licences: CC0 1.0, OFL 1.1 for fonts, CC BY 4.0 for weather that is credited, and Own work.',
  )
  process.exit(1)
}
console.log(
  `Asset files with a source and an accepted licence: ${files.length} of ${files.length}.`,
)

/** What is wrong with the credit for weather data that asks for it. */
function missingCredit(file, licence) {
  const text = readFileSync(join(folder, file), 'utf8')
  const says = (key) => new RegExp(`^# ${key}: (.*\\S)`, 'm').exec(text)?.[1]
  const credit = says('credit')
  if (says('licence') !== licence) return [`${file} does not say itself that it is ${licence}.`]
  if (credit === undefined) return [`${file} does not say what its credit text is.`]
  if (!credits.includes(credit)) return [`${CREDITS} lacks the credit text of ${file}: ${credit}`]
  return []
}

/** The rows of the credits table, each as an object with the column names as keys. */
function readCredits(text) {
  const lines = text.split(/\r?\n/).map((line) => line.trim())
  const header = lines.findIndex((line) => cells(line).join() === COLUMNS.join())
  if (header === -1) {
    console.error(`${CREDITS} has no table with the columns ${COLUMNS.join(', ')}.`)
    process.exit(1)
  }
  const rows = []
  // The line after the header is the one with dashes.
  for (const line of lines.slice(header + 2)) {
    if (!line.startsWith('|')) break
    const values = cells(line)
    rows.push(Object.fromEntries(COLUMNS.map((column, i) => [column, values[i] ?? ''])))
  }
  return rows
}

function cells(line) {
  return line
    .replace(/^\||\|$/g, '')
    .split('|')
    .map((cell) => cell.trim())
}

// Checks the licences of the npm packages that ship with the app, against the list in deny.toml.
//
//   node scripts/check-npm-licences.mjs            checks app/
//   node scripts/check-npm-licences.mjs FOLDER     checks another folder with a package-lock.json
//
// With --json it prints the packages that ship, for scripts/write-licence-list.mjs.
//
// It reads only package-lock.json, so the packages do not have to be installed.

import { readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

const { values: options, positionals } = parseArgs({
  allowPositionals: true,
  options: { json: { type: 'boolean' } },
})

const root = join(import.meta.dirname, '..')

// The devDependencies in app/package.json that only developers use. All others count as shipped,
// because the build copies what the app uses into the app. A new package is therefore checked until
// someone adds it here.
const DEVELOPER_TOOLS = new Set([
  '@eslint/js',
  '@playwright/test',
  '@types/node',
  '@types/three',
  'electron-builder',
  'electron-vite',
  'eslint',
  'eslint-config-prettier',
  'prettier',
  'typescript',
  'typescript-eslint',
  'vite',
  'vitest',
])

// Packages that a shipped package uses only while it is installed: these download Electron.
const INSTALL_ONLY = {
  electron: new Set(['@electron-internal/extract-zip', '@electron/get']),
}

// Fonts may also have the Open Font License. These npm scopes contain nothing but fonts.
const FONT_PACKAGE = /^@fontsource(-variable)?\//
const FONT_LICENCE = 'OFL-1.1'

const folder = resolve(positionals[0] ?? join(root, 'app'))
const allowed = readAllowed()
const { packages } = JSON.parse(readFileSync(join(folder, 'package-lock.json'), 'utf8'))

const problems = []
const shipped = findShipped()
for (const key of shipped) {
  const { version, license } = packages[key]
  const name = nameOf(key)
  const accepted = FONT_PACKAGE.test(name) ? new Set([...allowed, FONT_LICENCE]) : allowed
  if (!isAllowed(license, accepted)) {
    problems.push(`${name} ${version} has the licence "${license ?? 'none given'}".`)
  }
}

if (problems.length > 0) {
  console.error('These npm packages may not ship with the app:')
  for (const problem of problems) console.error(`- ${problem}`)
  console.error(`Accepted licences: ${[...allowed].join(', ')}, and ${FONT_LICENCE} for fonts.`)
  console.error('If only developers use a package, add it to DEVELOPER_TOOLS in this script.')
  process.exit(1)
}
if (options.json) {
  const list = [...shipped].map((key) => {
    const { version, license } = packages[key]
    return { name: nameOf(key), version, license, folder: join(folder, key) }
  })
  console.log(JSON.stringify(list))
} else {
  console.log(
    `npm packages that ship with an accepted licence: ${shipped.size} of ${shipped.size}.`,
  )
}

/** The `allow` list in deny.toml. */
function readAllowed() {
  const text = readFileSync(join(root, 'deny.toml'), 'utf8').replace(/^\s*#.*$/gm, '')
  const list = /^allow\s*=\s*\[([^\]]*)\]/m.exec(text)?.[1] ?? ''
  const names = [...list.matchAll(/"([^"]+)"/g)].map((match) => match[1])
  if (names.length === 0) throw new Error('deny.toml has no list of allowed licences.')
  return new Set(names)
}

/** The keys in package-lock.json of all packages that ship, with the packages they need. */
function findShipped() {
  const found = new Set()
  const app = packages['']
  const direct = [
    ...Object.keys({ ...app.dependencies, ...app.optionalDependencies }),
    ...Object.keys(app.devDependencies ?? {}).filter((name) => !DEVELOPER_TOOLS.has(name)),
  ]
  const queue = direct.map((name) => ['', name])

  while (queue.length > 0) {
    const [from, name] = queue.pop()
    const key = resolvePackage(from, name)
    if (key === undefined) {
      problems.push(
        `${name} is needed by ${nameOf(from) || 'the app'}, but is not in the lock file.`,
      )
      continue
    }
    if (found.has(key)) continue
    found.add(key)

    const entry = packages[key]
    const optionalPeers = entry.peerDependenciesMeta ?? {}
    const needed = Object.keys({
      ...entry.dependencies,
      ...entry.optionalDependencies,
      ...entry.peerDependencies,
    }).filter((need) => !optionalPeers[need]?.optional && !INSTALL_ONLY[nameOf(key)]?.has(need))
    queue.push(...needed.map((need) => [key, need]))
  }
  return found
}

/** Finds a package as Node does: beside the package that needs it, then one folder up each time. */
function resolvePackage(from, name) {
  for (let base = from; ; base = base.slice(0, Math.max(0, base.lastIndexOf('/node_modules/')))) {
    const key = `${base === '' ? '' : `${base}/`}node_modules/${name}`
    if (packages[key]) return key
    if (base === '') return undefined
  }
}

/** The real name, also of a package that is installed under another one. */
function nameOf(key) {
  return packages[key].name ?? key.split('node_modules/').pop()
}

/**
 * Whether an SPDX expression, such as "(MIT OR GPL-3.0-only) AND ISC", can be met with the accepted
 * licences alone. False for everything that is not an SPDX expression.
 */
function isAllowed(expression, accepted) {
  if (typeof expression !== 'string') return false
  const tokens = expression.match(/[()]|[^\s()]+/g) ?? []
  let valid = true

  function either() {
    let result = both()
    while (tokens[0] === 'OR') {
      tokens.shift()
      result = both() || result
    }
    return result
  }
  function both() {
    let result = one()
    while (tokens[0] === 'AND') {
      tokens.shift()
      result = one() && result
    }
    return result
  }
  function one() {
    const token = tokens.shift()
    if (token === '(') {
      const result = either()
      if (tokens.shift() !== ')') valid = false
      return result
    }
    if (token === undefined || [')', 'AND', 'OR'].includes(token)) valid = false
    return accepted.has(token)
  }

  const result = either()
  return result && valid && tokens.length === 0
}

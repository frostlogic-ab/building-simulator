// Writes the licences of all code that ships with the app to app/out/licences/, where the app opens
// them. It stops when the licence checks fail.
//
//   node scripts/write-licence-list.mjs
//
// It needs the packages in app/node_modules, and cargo-deny.

import { execFileSync } from 'node:child_process'
import {
  copyFileSync,
  cpSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { dirname, join } from 'node:path'

const root = join(import.meta.dirname, '..')
const app = join(root, 'app')
const out = join(app, 'out/licences')

/** The programs that ship. Everything they are built from ships with them. */
const PROGRAMS = ['bsim-core', 'bsim-bms']

const LICENCE_FILE = /^(licen[cs]e|copying|copyright|notice|unlicense)/i

// What the packages do not say about themselves. See THIRD_PARTY.md.
const NOTES = {
  electron:
    'Electron contains Chromium, Node.js and other software, which has a list of its own in the Help menu.',
  'libsqlite3-sys': 'Contains SQLite, which is in the public domain.',
}

// The licence of packages that leave it out, from their repository at the commit that they were made
// from. Look at it again when their version changes.
const TEXTS_FROM_SOURCE = {
  'https://github.com/freeopcua/async-opcua': 'async-opcua.txt',
  'https://github.com/jscott3201/rusty-bacnet': 'rusty-bacnet.txt',
}

run('cargo', ['deny', 'check', 'licenses'], { stdio: 'inherit' })
const npmPackages = JSON.parse(
  run(process.execPath, [join(root, 'scripts/check-npm-licences.mjs'), '--json']),
)
const crates = shippedCrates()

const npmEntries = npmPackages.map((it) => ({
  ...it,
  source: npmSource(it.folder),
  texts: licenceTexts(it.folder),
}))
const crateEntries = crates.map((it) => ({ ...it, texts: licenceTexts(it.folder) }))
addMissingTexts([...npmEntries, ...crateEntries])

rmSync(out, { recursive: true, force: true })
mkdirSync(out, { recursive: true })
writeFileSync(join(out, 'third-party.html'), page())
copyFileSync(join(root, 'LICENSE'), join(out, 'LICENSE.txt'))
// The list of the assets, and the licence files that must stay with the fonts.
cpSync(join(root, 'assets'), join(out, 'assets'), {
  recursive: true,
  filter: (path) => statSync(path).isDirectory() || /\.(md|txt)$/.test(path),
})
// Electron and Rust come with these lists.
copyFileSync(
  join(app, 'node_modules/electron/dist/LICENSES.chromium.html'),
  join(out, 'chromium.html'),
)
copyFileSync(
  join(run('rustc', ['--print', 'sysroot']).trim(), 'share/doc/rust/COPYRIGHT-library.html'),
  join(out, 'rust-standard-library.html'),
)
console.log(
  `Licences of ${npmEntries.length} npm packages and ${crateEntries.length} Rust crates are in ${out}.`,
)

function run(command, args, options) {
  try {
    return execFileSync(command, args, {
      cwd: root,
      encoding: 'utf8',
      maxBuffer: 2 ** 28,
      stdio: ['ignore', 'pipe', 'inherit'],
      ...options,
    })
  } catch (error) {
    // The command has said why.
    console.error(`\n${command} ${args.join(' ')} failed: ${error.message}`)
    console.error('CONTRIBUTING.md says what has to be installed.')
    process.exit(1)
  }
}

/** The crates that are built into the programs on this system, without our own. */
function shippedCrates() {
  const target = /^host: (.+)$/m.exec(run('rustc', ['-vV']))[1]
  const { packages, resolve } = JSON.parse(
    run('cargo', ['metadata', '--format-version=1', '--locked', `--filter-platform=${target}`]),
  )
  const nodes = new Map(resolve.nodes.map((node) => [node.id, node]))
  const found = new Set()
  const queue = packages.filter(({ name }) => PROGRAMS.includes(name)).map(({ id }) => id)
  while (queue.length > 0) {
    const id = queue.pop()
    if (found.has(id)) continue
    found.add(id)
    // Without a kind, it is needed by the program itself, not only to build or test it.
    const needed = nodes.get(id).deps.filter((it) => it.dep_kinds.some(({ kind }) => kind === null))
    queue.push(...needed.map((it) => it.pkg))
  }
  return packages
    .filter(({ id, source }) => found.has(id) && source !== null)
    .map(({ name, version, license, manifest_path, repository }) => ({
      name,
      version,
      license,
      source: repository,
      folder: dirname(manifest_path),
    }))
}

/** Where the source code of an npm package is. Some licences ask us to say so. */
function npmSource(folder) {
  const { repository } = JSON.parse(readFileSync(join(folder, 'package.json'), 'utf8'))
  return typeof repository === 'string' ? repository : repository?.url
}

/** The licence files of a package. Some have a folder of them. */
function licenceTexts(folder) {
  return readdirSync(folder, { withFileTypes: true })
    .filter((entry) => LICENCE_FILE.test(entry.name))
    .flatMap((entry) => {
      const path = join(folder, entry.name)
      return entry.isDirectory() ? readdirSync(path).map((name) => join(path, name)) : [path]
    })
    .map((path) => readFileSync(path, 'utf8').trim())
}

/**
 * Some packages name their licence but leave the text out. The text of Apache 2.0 is the same for
 * all, so it can come from another package. Other licences have the name of the author in them, so
 * scripts/licences/ has those.
 */
function addMissingTexts(entries) {
  const texts = entries.flatMap((entry) => entry.texts)
  const apache = texts.find((text) => /^\s*Apache License\s+Version 2\.0/.test(text))
  for (const entry of entries.filter(({ texts }) => texts.length === 0)) {
    const file = TEXTS_FROM_SOURCE[entry.source]
    if (file) {
      entry.texts.push(readFileSync(join(root, 'scripts/licences', file), 'utf8').trim())
      continue
    }
    if (!apache || !/\bApache-2\.0\b/.test(entry.license)) {
      console.error(`${entry.name} ${entry.version} (${entry.license}) has no licence text.`)
      process.exit(1)
    }
    entry.texts.push(apache)
  }
}

function page() {
  return `<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'" />
    <title>Third-Party Licences</title>
    <style>
      :root { color-scheme: light dark; font-family: system-ui, sans-serif; }
      body { margin: 2rem auto; max-width: 48rem; padding: 0 1.5rem; line-height: 1.5; }
      summary { padding: 0.25rem 0; cursor: pointer; }
      pre { overflow-x: auto; white-space: pre-wrap; font-size: 0.8rem; }
    </style>
  </head>
  <body>
    <h1>Third-party licences</h1>
    <p>Building Simulator contains the software below. Choose a name to read its licence.
      Chromium and the Rust standard library have lists of their own in the Help menu.</p>
    ${section('App', npmEntries)}
    ${section('Core and BMS', crateEntries)}
  </body>
</html>
`
}

function section(title, entries) {
  const sorted = entries.toSorted(
    (a, b) => a.name.localeCompare(b.name, 'en') || a.version.localeCompare(b.version, 'en'),
  )
  return `<h2>${title}</h2>\n${sorted.map(details).join('\n')}`
}

function details({ name, version, license, source, texts }) {
  const notes = [NOTES[name], source && `Source: ${source}`].filter(Boolean)
  return `<details>
<summary><strong>${escape(name)}</strong> ${escape(version)} – ${escape(license)}</summary>
${notes.map((note) => `<p>${escape(note)}</p>`).join('\n')}
${texts.map((text) => `<pre>${escape(text)}</pre>`).join('\n')}
</details>`
}

function escape(text) {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}

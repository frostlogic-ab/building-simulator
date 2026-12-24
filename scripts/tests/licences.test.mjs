// Runs the two licence scripts on small made-up folders.

import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { test } from 'node:test'

/** Runs a script on a folder with these files, and gives its exit code and all it printed. */
function run(t, script, files, ...options) {
  const folder = mkdtempSync(join(tmpdir(), 'licences-'))
  t.after(() => rmSync(folder, { recursive: true }))
  for (const [name, content] of Object.entries(files)) {
    mkdirSync(dirname(join(folder, name)), { recursive: true })
    writeFileSync(join(folder, name), content)
  }
  const result = spawnSync(
    process.execPath,
    [join(import.meta.dirname, '..', script), folder, ...options],
    {
      encoding: 'utf8',
    },
  )
  return { status: result.status, output: result.stdout + result.stderr }
}

/** `packages` as in package-lock.json, without "node_modules/" before the first name. */
function checkPackages(t, app, packages, ...options) {
  const entries = Object.entries(packages).map(([name, entry]) => [
    `node_modules/${name}`,
    { version: '1.0.0', ...entry },
  ])
  const lock = { lockfileVersion: 3, packages: { '': app, ...Object.fromEntries(entries) } }
  const files = { 'package-lock.json': JSON.stringify(lock) }
  return run(t, 'check-npm-licences.mjs', files, ...options)
}

function checkLicence(t, license, name = 'some-package') {
  return checkPackages(t, { devDependencies: { [name]: '1' } }, { [name]: { license } })
}

function checkAssets(t, rows, files) {
  const table = ['| What | Used for | Licence | Source |', '|---|---|---|---|', ...rows]
  const contents = Object.fromEntries(files.map((file) => [file, '']))
  return run(t, 'check-assets.mjs', {
    'CREDITS.md': `# Credits\n\n${table.join('\n')}\n`,
    ...contents,
  })
}

function assertFails({ status, output }, message) {
  assert.equal(status, 1, output)
  assert.match(output, message)
}

function assertPasses({ status, output }) {
  assert.equal(status, 0, output)
}

test('a GPL package that ships fails', (t) => {
  assertFails(
    checkLicence(t, 'GPL-3.0-only'),
    /some-package 1\.0\.0 has the licence "GPL-3\.0-only"/,
  )
})

test('a GPL package that a shipped package needs fails', (t) => {
  const app = { dependencies: { outer: '1' } }
  const outer = { license: 'MIT', dependencies: { inner: '1' } }
  const beside = { outer, inner: { license: 'GPL-2.0-or-later' } }
  assertFails(checkPackages(t, app, beside), /inner 1\.0\.0/)

  // The package gets the version in its own folder, not the one beside it.
  const inside = {
    outer,
    inner: { license: 'MIT' },
    'outer/node_modules/inner': { license: 'AGPL-3.0-only' },
  }
  assertFails(checkPackages(t, app, inside), /AGPL-3\.0-only/)
})

test('a GPL package that only a developer tool needs passes', (t) => {
  const app = { devDependencies: { eslint: '1', three: '1' } }
  const packages = {
    eslint: { license: 'MIT', dependencies: { inner: '1' } },
    inner: { license: 'GPL-3.0-only' },
    three: { license: 'MIT' },
  }
  assertPasses(checkPackages(t, app, packages))
})

test('--json lists the packages that ship', (t) => {
  const app = { devDependencies: { eslint: '1', outer: '1' } }
  const packages = {
    eslint: { license: 'MIT' },
    outer: { license: 'MIT', dependencies: { inner: '1' } },
    inner: { license: 'ISC' },
  }
  const result = checkPackages(t, app, packages, '--json')
  assertPasses(result)
  const names = JSON.parse(result.output).map(({ name, license }) => `${name} ${license}`)
  assert.deepEqual(names.toSorted(), ['inner ISC', 'outer MIT'])
})

test('a package must be usable with accepted licences alone', (t) => {
  for (const license of ['MIT', '(MIT OR GPL-3.0-only)', '(MIT OR GPL-3.0-only) AND ISC']) {
    assertPasses(checkLicence(t, license))
  }
  const refused = [
    undefined,
    '',
    'UNLICENSED',
    'SEE LICENSE IN LICENSE.md',
    'PolyForm-Noncommercial-1.0.0',
    'MIT AND GPL-3.0-only',
    'MIT OR',
    'MIT ISC',
  ]
  for (const license of refused) assertFails(checkLicence(t, license), /some-package/)
})

test('the font licence is accepted for font packages only', (t) => {
  assertPasses(checkLicence(t, 'OFL-1.1', '@fontsource-variable/some-font'))
  assertFails(checkLicence(t, 'OFL-1.1'), /some-package/)
})

test('an asset file without a row fails', (t) => {
  const row = '| Oak: `wood/oak.jpg` | Floor | CC0 1.0 | https://example.com/oak |'
  assertPasses(checkAssets(t, [row], ['wood/oak.jpg']))
  assertFails(
    checkAssets(t, [row], ['wood/oak.jpg', 'wood/pine.jpg']),
    /wood\/pine\.jpg has no row in the table/,
  )
})

test('an asset row needs an accepted licence, a source and a file', (t) => {
  const file = 'oak.jpg'
  const row = (licence, source) => `| \`${file}\` | Floor | ${licence} | ${source} |`
  assertPasses(checkAssets(t, [row('Own work', 'Made with Blender')], [file]))
  assertFails(checkAssets(t, [row('CC BY 4.0', 'https://example.com')], [file]), /"CC BY 4\.0"/)
  assertFails(checkAssets(t, [row('', 'https://example.com')], [file]), /the licence ""/)
  assertFails(checkAssets(t, [row('CC0 1.0', '')], [file]), /no source/)
  assertFails(checkAssets(t, [row('CC0 1.0', 'https://example.com')], []), /no such file/)
})

test('the font licence is accepted for font files only', (t) => {
  const row = (file) => `| \`${file}\` | Text | OFL 1.1 | https://example.com |`
  const font = ['font/some.woff2', 'font/OFL.txt']
  assertPasses(checkAssets(t, font.map(row), font))
  assertFails(checkAssets(t, [row('oak.jpg')], ['oak.jpg']), /not a font/)
})

test('weather may ask for credit, if the credit text is there', (t) => {
  const file = 'weather/stockholm-2019.csv'
  const row = (name, licence = 'CC BY 4.0 SE') =>
    `| \`${name}\` | Weather | ${licence} | https://example.com |`
  const weather = (header) => ({ [file]: `${header}\ntime,temperature_c\n2019-01-01T00:00,4.5\n` })
  const header = '# licence: CC BY 4.0 SE\n# credit: Weather data from SMHI. Changed: some.'
  const credit = '\nWeather data from SMHI. Changed: some.\n'
  const check = (files, text = '', rows = [row(file)]) => {
    const table = ['| What | Used for | Licence | Source |', '|---|---|---|---|', ...rows]
    return run(t, 'check-assets.mjs', { 'CREDITS.md': `${table.join('\n')}\n${text}`, ...files })
  }

  assertPasses(check(weather(header), credit))
  assertFails(check(weather(header)), /lacks the credit text of weather\/stockholm-2019\.csv/)
  assertFails(check(weather('# licence: CC BY 4.0 SE'), credit), /what its credit text is/)
  assertFails(check(weather(header.replace('4.0 SE', '3.0')), credit), /does not say itself/)
  // Only this licence, and only for weather.
  const strict = 'CC BY-NC 4.0'
  assertFails(check(weather(header), credit, [row(file, strict)]), /"CC BY-NC 4\.0"/)
  const picture = 'textures/oak.jpg'
  assertFails(check({ [picture]: header }, credit, [row(picture)]), /"CC BY 4\.0 SE"/)
})

test('credits without the table fail', (t) => {
  assertFails(run(t, 'check-assets.mjs', { 'CREDITS.md': '# Credits\n' }), /no table/)
})

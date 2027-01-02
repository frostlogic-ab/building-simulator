// Tests what the release job asks, on small made-up folders.

import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { test } from 'node:test'
import { changesPage, limitsPage, versionsIn } from '../changes.mjs'
import { missingForSigning, SIGNING } from '../signing.mjs'

const CHANGELOG = '# Changes\n\nAbout.\n\n## 0.2.0\n\n- **New:** a pump\n\n## 0.1.0\n\nThe first.\n'

/** Runs release.mjs on a repository with these versions. */
function release(t, options, versions = {}) {
  const { app = '0.2.0', lock = app, programs = app, changelog = CHANGELOG } = versions
  const root = mkdtempSync(join(tmpdir(), 'release-'))
  t.after(() => rmSync(root, { recursive: true }))
  const files = {
    'app/package.json': JSON.stringify({ version: app }),
    'app/package-lock.json': JSON.stringify({
      version: lock,
      packages: { '': { version: lock } },
    }),
    'Cargo.toml': `[workspace]\nmembers = ["core"]\n\n[workspace.package]\nversion = "${programs}"\n`,
    'CHANGELOG.md': changelog,
  }
  for (const [name, content] of Object.entries(files)) {
    mkdirSync(dirname(join(root, name)), { recursive: true })
    writeFileSync(join(root, name), content)
  }
  const result = spawnSync(
    process.execPath,
    [join(import.meta.dirname, '../release.mjs'), ...options],
    { encoding: 'utf8', env: { ...process.env, BSIM_RELEASE_ROOT: root } },
  )
  return { status: result.status, output: result.stdout + result.stderr }
}

test('accepts the tag of the version that is the same everywhere', (t) => {
  assert.equal(release(t, ['check', 'v0.2.0']).status, 0)
  assert.equal(release(t, ['check']).status, 0)
})

test('refuses a tag of another version', (t) => {
  for (const tag of ['v0.1.0', '0.2.0', 'v0.2.0-beta.1', '']) {
    const { status, output } = release(t, ['check', tag])
    assert.equal(status, 1, tag)
    assert.match(output, /The tag must be v0\.2\.0/)
  }
})

test('names each file with another version', (t) => {
  const { status, output } = release(t, ['check'], {
    lock: '0.1.0',
    programs: '0.1.1',
  })
  assert.equal(status, 1)
  assert.match(output, /package-lock\.json has version 0\.1\.0/)
  assert.match(output, /Cargo\.toml has version 0\.1\.1/)
})

test('refuses a version without changes', (t) => {
  const { status, output } = release(t, ['check'], { app: '0.3.0' })
  assert.equal(status, 1)
  assert.match(output, /no changes under "## 0\.3\.0"/)
})

test('writes only the changes of this version on the page of the release', (t) => {
  const { status, output } = release(t, ['notes'])
  assert.equal(status, 0)
  assert.match(output, /a pump/)
  assert.doesNotMatch(output, /The first/)
  assert.match(output, /Building-Simulator-0\.2\.0-windows-x64\.exe/)
})

test('names what is missing for signing, but never a value', () => {
  const names = Object.values(SIGNING).flat()
  assert.deepEqual(missingForSigning({}), names)
  const all = Object.fromEntries(names.map((name) => [name, 'secret']))
  assert.deepEqual(missingForSigning(all), [])
  // GitHub gives an empty text for a secret that does not exist.
  assert.deepEqual(missingForSigning({ ...all, CSC_LINK: '' }), ['CSC_LINK'])
  assert.deepEqual(missingForSigning({ ...all, CSC_LINK: '' }, ['win32']), [])
})

test('makes a page of the changes, with the version of the app', () => {
  const page = changesPage(CHANGELOG.replace('a pump', 'a `pump` <b>'), '0.2.0')
  assert.match(page, /You have version 0\.2\.0/)
  assert.match(
    page,
    /<h2>Version 0\.2\.0<\/h2>\n<ul>\n<li><strong>New:<\/strong> a <code>pump<\/code> &lt;b&gt;<\/li>/,
  )
  assert.match(page, /<h2>Version 0\.1\.0<\/h2>\n<p>The first\.<\/p>/)
  // What is before the first version is about the file.
  assert.doesNotMatch(page, /About/)
})

test('makes a page of the known limits, and of nothing else in the file', () => {
  const text =
    '# A\n\n## Before\n\nNo.\n\n## Known limits\n\n### Heat\n\n- **No** draught\n\n## After\n\nNo.\n'
  const page = limitsPage(text)
  assert.match(
    page,
    /<h1>Known limits<\/h1>\n\s*<h2>Heat<\/h2>\n<ul>\n<li><strong>No<\/strong> draught<\/li>/,
  )
  assert.doesNotMatch(page, /No\./)
  assert.throws(() => limitsPage('# A\n\n## Before\n\nNo.\n'), /Known limits/)
})

test('reads a file with the line ends of Windows', () => {
  assert.deepEqual(
    versionsIn(CHANGELOG.replaceAll('\n', '\r\n')).map((it) => it.version),
    ['0.2.0', '0.1.0'],
  )
})

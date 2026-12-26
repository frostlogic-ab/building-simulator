// What .github/workflows/release.yml asks before and after it makes the packages.
//
//   node scripts/release.mjs check           the version is the same everywhere, and has its changes
//   node scripts/release.mjs check v0.1.0    the same, and this tag is that version
//   node scripts/release.mjs notes           the changes of this version, for the page of the release
//   node scripts/release.mjs missing-keys    the names of what is not set for signing, on one line

import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { versionsIn } from './changes.mjs'
import { missingForSigning } from './signing.mjs'

const [command, tag] = process.argv.slice(2)
// The tests give a folder of their own.
const root = process.env.BSIM_RELEASE_ROOT ?? join(import.meta.dirname, '..')

const read = (file) => readFileSync(join(root, file), 'utf8')

switch (command) {
  case 'check':
    check()
    break
  case 'notes':
    console.log(notes())
    break
  case 'missing-keys':
    console.log(missingForSigning(process.env).join(', '))
    break
  default:
    console.error('Use: node scripts/release.mjs check [TAG] | notes | missing-keys')
    process.exit(2)
}

function appVersion() {
  return JSON.parse(read('app/package.json')).version
}

function changes(version) {
  return versionsIn(read('CHANGELOG.md')).find((it) => it.version === version)?.text
}

function check() {
  const version = appVersion()
  const lock = JSON.parse(read('app/package-lock.json'))
  const programs = /^\[workspace\.package\][^[]*?^version = "([^"]+)"/m.exec(
    read('Cargo.toml'),
  )?.[1]
  const problems = []
  const expect = (what, found) => {
    if (found !== version) {
      problems.push(`${what} has version ${found ?? 'none'}, but app/package.json has ${version}.`)
    }
  }
  expect('app/package-lock.json', lock.version)
  expect('The app in app/package-lock.json', lock.packages?.['']?.version)
  expect('[workspace.package] in Cargo.toml', programs)
  if (!changes(version)) problems.push(`CHANGELOG.md has no changes under "## ${version}".`)
  if (tag !== undefined && tag !== `v${version}`) {
    problems.push(
      `The tag is ${tag}, but app/package.json has ${version}. The tag must be v${version}.`,
    )
  }

  if (problems.length > 0) {
    const mark = process.env.GITHUB_ACTIONS === 'true' ? '::error::' : ''
    for (const problem of problems) console.error(mark + problem)
    process.exit(1)
  }
  console.log(`Version ${version} is the same everywhere, and CHANGELOG.md has its changes.`)
}

function notes() {
  const version = appVersion()
  const text = changes(version)
  if (!text) {
    console.error(`CHANGELOG.md has no changes under "## ${version}".`)
    process.exit(1)
  }
  const guide = `https://github.com/frostlogic-ab/building-simulator/blob/v${version}/docs/install.md`
  return `${text}

## Install

| System | File |
|---|---|
| Windows (x64) | \`Building-Simulator-${version}-windows-x64.exe\` |
| macOS on Apple Silicon | \`Building-Simulator-${version}-macos-arm64.dmg\` |

[How to install it](${guide}), and what your system may ask. \`SHA256SUMS.txt\` has the checksum of each file.`
}

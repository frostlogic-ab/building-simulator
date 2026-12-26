// Writes what is new in each version to app/out/changes.html, where the app opens it.
//
//   node scripts/write-changes.mjs

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { changesPage } from './changes.mjs'

const root = join(import.meta.dirname, '..')
const out = join(root, 'app/out')

const { version } = JSON.parse(readFileSync(join(root, 'app/package.json'), 'utf8'))
const changelog = readFileSync(join(root, 'CHANGELOG.md'), 'utf8')
mkdirSync(out, { recursive: true })
writeFileSync(join(out, 'changes.html'), changesPage(changelog, version))
console.log(`What is new in each version is in ${join(out, 'changes.html')}.`)

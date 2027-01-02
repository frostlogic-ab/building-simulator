// Writes the pages of the Help menu to app/out/, where the app opens them: what is new in each version
// to changes.html, and what the simulation leaves out or gets wrong to limits.html.
//
//   node scripts/write-changes.mjs

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { changesPage, limitsPage } from './changes.mjs'

const root = join(import.meta.dirname, '..')
const out = join(root, 'app/out')

const { version } = JSON.parse(readFileSync(join(root, 'app/package.json'), 'utf8'))
const changelog = readFileSync(join(root, 'CHANGELOG.md'), 'utf8')
mkdirSync(out, { recursive: true })
writeFileSync(join(out, 'changes.html'), changesPage(changelog, version))
writeFileSync(
  join(out, 'limits.html'),
  limitsPage(readFileSync(join(root, 'docs/office.md'), 'utf8')),
)
console.log(`What is new and the known limits are in ${join(out, 'changes.html')} and limits.html.`)

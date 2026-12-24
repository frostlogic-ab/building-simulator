// Shows that the first slice does what section 12 of the spec asks: runs the tests in tests/slice-1/
// and prints a table of the ten points with what was measured.
//
//   node scripts/slice-1.mjs             all points, in about eleven minutes
//                                        (25 without a graphics card, with BSIM_FORCE_WEBGL=1)
//   node scripts/slice-1.mjs 5 8         only these points
//
// It needs Rust, Node.js, uv and cargo-deny, and the packages in app/node_modules. CONTRIBUTING.md
// has more.

import { spawnSync } from 'node:child_process'
import { appendFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { run } from 'node:test'

const root = join(import.meta.dirname, '..')
const folder = join(root, 'tests/slice-1')
const POINTS = 10

// The app draws the building and is measured with a clock, so nothing heavy may run beside it. The
// test in real time does next to nothing, and takes ten minutes. But without a graphics card the app
// draws with all processors, and the building then runs slower than real time beside it.
const HAS_GRAPHICS_CARD = process.env.BSIM_FORCE_WEBGL !== '1'
const IN_REAL_TIME = ['03-room-at-1x.test.mts']
const WITH_THE_APP = ['05-outside-client.test.mts', '08-click-to-3d.test.mts']

const wanted = process.argv.slice(2).map(Number)
const unknown = wanted.filter((it) => !Number.isInteger(it) || it < 1 || it > POINTS)
if (unknown.length > 0) {
  console.error(`The points are 1 to ${POINTS}.`)
  process.exit(2)
}

const pointOf = (file) => Number.parseInt(file, 10)
const files = readdirSync(folder)
  .filter((file) => file.endsWith('.test.mts'))
  .filter((file) => wanted.length === 0 || wanted.includes(pointOf(file)))
  .sort()
const missing = (
  wanted.length > 0 ? wanted : Array.from({ length: POINTS }, (_, i) => i + 1)
).filter((point) => !files.some((file) => pointOf(file) === point))
if (missing.length > 0) {
  console.error(`There is no test for point ${missing.join(', ')}.`)
  process.exit(1)
}

// First, so that the tests do not wait for each other.
for (const command of [
  'cargo build --release --package bsim-core --package bsim-bms',
  'cargo test --release --no-run --package bsim-core --package bsim-bms',
  // The app starts these.
  'cargo build --package bsim-core --package bsim-bms',
  'npm --prefix app run build',
]) {
  console.log(`> ${command}`)
  const { status } = spawnSync(command, { cwd: root, shell: true, stdio: 'inherit' })
  if (status !== 0) process.exit(1)
}

/** Runs test files, and gives a row of the table for each. */
async function rowsOf(some, concurrency) {
  if (some.length === 0) return []
  const rows = new Map(some.map((file) => [file, { file, passed: false, tests: [], measured: [] }]))
  const rowOf = ({ file }) => rows.get(some.find((it) => file?.endsWith(it)))
  const events = run({ files: some.map((file) => join(folder, file)), concurrency })
  events.on('test:pass', (event) => {
    const row = rowOf(event)
    if (!row || event.nesting > 0 || event.skip || event.todo) return
    row.title = event.name
    row.passed = true
    console.log(`pass  ${event.name} (${(event.details.duration_ms / 1000).toFixed(0)} s)`)
  })
  events.on('test:fail', (event) => {
    const row = rowOf(event)
    if (row) row.failed = true
    if (row && event.nesting === 0) row.title = event.name
    const error = event.details.error
    console.error(`FAIL  ${event.name}\n${error.cause?.stack ?? error.cause ?? error.stack}`)
  })
  events.on('test:diagnostic', (event) => {
    const [, what, text] = /^(test|measured): (.*)$/.exec(event.message) ?? []
    if (what) rowOf(event)?.[what === 'test' ? 'tests' : 'measured'].push(text)
  })
  // The events only come while someone reads the stream.
  for await (const _ of events);
  return [...rows.values()]
}

const isIn = (list) => (file) => list.includes(file)
const others = files.filter((file) => !isIn([...IN_REAL_TIME, ...WITH_THE_APP])(file))
console.log(`> The tests in tests/slice-1/, of which the longest takes ten minutes`)
const inRealTime = () => rowsOf(files.filter(isIn(IN_REAL_TIME)), 1)
const besideThem = HAS_GRAPHICS_CARD ? inRealTime() : []
const rows = [
  ...(await rowsOf(others, true)),
  ...(HAS_GRAPHICS_CARD ? [] : await inRealTime()),
  ...(await rowsOf(files.filter(isIn(WITH_THE_APP)), 1)),
  ...(await besideThem),
].sort((a, b) => files.indexOf(a.file) - files.indexOf(b.file))

const isGood = (row) => row.passed && !row.failed && row.measured.length > 0
const cell = (text) => text.replaceAll('|', '\\|')
const table = [
  '| Done when | Measured | Test | Result |',
  '|---|---|---|---|',
  ...rows.map((row) => {
    const measured = row.measured.map(cell).join('<br>') || '–'
    const tests =
      row.tests.map((it) => `\`${cell(it)}\``).join('<br>') || `\`tests/slice-1/${row.file}\``
    return `| ${cell(row.title ?? row.file)} | ${measured} | ${tests} | ${isGood(row) ? 'Pass' : '**Fail**'} |`
  }),
].join('\n')
console.log(`\n${table}\n`)
if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${table}\n`)

const failed = rows.filter((row) => !isGood(row))
if (failed.length > 0) {
  console.error(`Not done: ${failed.map(({ file }) => file).join(', ')}`)
  process.exit(1)
}
console.log(wanted.length > 0 ? 'These points pass.' : `All ${POINTS} points pass.`)

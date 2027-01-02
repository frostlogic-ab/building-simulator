// Shows that the whole office works: runs its weeks, its protocols, what depends on what in it and the
// end-to-end tests of the app, makes the package and tests that too, and prints one table.
//
//   node scripts/office.mjs                 all parts
//   node scripts/office.mjs weeks app       only these parts
//
// The parts are weeks, dependencies, protocols, app, people and package.
//
// It needs Rust, cargo-deny, Node.js and the packages in app/node_modules. Without a graphics card, set
// BSIM_FORCE_WEBGL=1. docs/office.md has the results. A part that fails does not stop the others.

import { spawn, spawnSync } from 'node:child_process'
import { appendFileSync } from 'node:fs'
import { join } from 'node:path'

const root = join(import.meta.dirname, '..')
const app = join(root, 'app')

const RELEASE = 'cargo build --release --package bsim-core --package bsim-bms'
const DEBUG = 'cargo build --package bsim-core --package bsim-bms'

/** The tests that look at how fast many people are drawn. */
const PEOPLE = 'life.spec.ts'
/** The tests that only look at the supermarket. `npm run e2e` in `app/` runs them with all others. */
const STORE = ['co2-plant.spec.ts', 'store.spec.ts']
/** The tests of the packaged app. They would take a package of another day, or be skipped without one. */
const PACKAGED = ['packaged-office.spec.ts', 'packaged.spec.ts']
/** What `life.spec.ts` says when it has measured the frame rate, and has not looked whether it is enough. */
const NOT_JUDGED = 'The frame rate was not judged'

/** What a part has measured, from what it has printed. Empty when it did not get that far. */
const found = (output, pattern, words) => {
  const match = pattern.exec(output)
  return match ? words(...match.slice(1)) : ''
}

/** How many tests came to each end, from what Playwright has printed. */
const counts = (output) =>
  ['passed', 'failed', 'flaky', 'skipped', 'did not run'].map((what) =>
    found(output, new RegExp(`^\\s*(\\d+) ${what}\\b`, 'm'), (count) => {
      return `${count} ${what === 'passed' ? 'tests passed' : what}`
    }),
  )

const parts = {
  weeks: {
    name: 'A week in winter and in summer, with the BMS',
    builds: [RELEASE],
    command: 'node tests/templates/run.mjs --only office',
    measured: (output) => {
      const missing = [...output.matchAll(/Missing: (-?[\d.]+)%/g)].map(([, it]) => Math.abs(it))
      const apart = [...output.matchAll(/at most ([\d.]+) K from what/g)].map(([, it]) =>
        Number(it),
      )
      return [
        found(output, /Runs: (\d+), simulated days in each: (\d+)/, (runs, days) => {
          return `${runs} runs of ${days} days`
        }),
        missing.length > 0 && `at most ${Math.max(...missing).toFixed(4)}% of the heat missing`,
        apart.length > 0 && `rooms at most ${Math.max(...apart)} K apart between protocols`,
      ]
    },
  },
  dependencies: {
    name: 'The dependencies between systems',
    builds: ['cargo test --release --no-run --package bsim-core --test office_dependencies'],
    command: 'cargo test --release --package bsim-core --test office_dependencies',
    measured: (output) => [found(output, /(\d+) passed/, (count) => `${count} tests passed`)],
  },
  protocols: {
    name: 'Every device over Modbus, BACnet and OPC UA',
    builds: [DEBUG],
    command: 'node tests/protocols/run.mjs',
    measured: (output) => [found(output, /^\S+ pass (\d+)/m, (count) => `${count} tests passed`)],
  },
  app: {
    name: 'The app, from end to end',
    // As in the packaged app, and much faster than a debug build when a test goes on to another hour.
    builds: [RELEASE, 'npm --prefix app run build'],
    env: { BSIM_RELEASE: '1' },
    // As in scripts/check.mjs, without another try for a test that fails.
    command: `npx playwright test --reporter list --grep-invert "${[PEOPLE, ...STORE, ...PACKAGED].join('|')}"`,
    cwd: app,
    measured: counts,
  },
  people: {
    name: 'The app with 72 people in the office',
    builds: [RELEASE, 'npm --prefix app run build'],
    env: { BSIM_RELEASE: '1' },
    // Alone, because it measures how fast the app draws.
    command: `npx playwright test e2e/${PEOPLE} --reporter list --workers 1`,
    cwd: app,
    measured: (output) => {
      const rates = [...output.matchAll(/^(\d+) frames per second with (?!.*slowed down)/gm)]
      return [
        ...counts(output),
        rates.length > 0 &&
          `at least ${Math.min(...rates.map(([, rate]) => Number(rate)))} frames per second`,
      ]
    },
    remark: (output) => output.includes(NOT_JUDGED) && 'frame rate not judged, no graphics card',
  },
  package: {
    name: 'The packaged app: section 3 of the spec',
    builds: [],
    // Not with the other builds, because it puts programs of its own where theirs are.
    command: `npm run package && npx playwright test ${PACKAGED.map((it) => `e2e/${it}`).join(' ')} --reporter list --workers 1`,
    cwd: app,
    measured: counts,
  },
}

/**
 * Those in a row run at the same time, and the rows one after the other. The weeks leave a processor
 * free. The protocols and the app are measured with a clock, so nothing heavy may run beside them.
 */
const ROWS = [['weeks', 'dependencies'], ['protocols'], ['app'], ['people'], ['package']]

const wanted = process.argv.slice(2)
const unknown = wanted.filter((it) => !Object.hasOwn(parts, it))
if (unknown.length > 0) {
  console.error(`Unknown part: ${unknown.join(', ')}. Use: ${Object.keys(parts).join(', ')}.`)
  process.exit(2)
}
const isWanted = (id) => wanted.length === 0 || wanted.includes(id)

// First, so that no part waits for the build of another.
const builds = new Set(
  ROWS.flat()
    .filter(isWanted)
    .flatMap((id) => parts[id].builds),
)
for (const command of builds) {
  console.log(`> ${command}`)
  const { status } = spawnSync(command, {
    cwd: root,
    shell: true,
    stdio: 'inherit',
  })
  if (status !== 0) process.exit(1)
}

/** Runs a part, and prints all of it when it has ended, so that two do not mix. */
function runPart(id) {
  const { name, command, cwd = root, env: own, measured, remark } = parts[id]
  console.log(`> ${command}`)
  const begun = performance.now()
  // Without colours, so that the numbers can be found. npx is a .cmd file on Windows, which only
  // starts through a shell.
  const env = {
    ...process.env,
    CI: 'true',
    FORCE_COLOR: '0',
    NO_COLOR: '1',
    ...own,
  }
  const child = spawn(command, { cwd, env, shell: true })
  let output = ''
  for (const stream of [child.stdout, child.stderr]) {
    stream.setEncoding('utf8').on('data', (text) => (output += text))
  }
  return new Promise((done) => {
    child.on('error', (error) => (output += error.message))
    child.on('close', (status) => {
      const minutes = (performance.now() - begun) / 60_000
      const numbers = measured(output).filter(Boolean)
      // A part that measured nothing has not shown anything.
      const isGood = status === 0 && numbers.length > 0
      // A few tests ask for another try themselves. One that needed it is no reason to fail, but
      // someone has to look at it.
      const flaky = found(output, /^\s*(\d+) flaky\b/m, (count) => `${count} flaky`)
      const remarks = [flaky, remark?.(output)].filter(Boolean)
      console.log(`\n${isGood ? 'pass' : 'FAIL'}  ${name}\n${output}`)
      done({ name, command, minutes, numbers, isGood, remarks })
    })
  })
}

const rows = []
for (const row of ROWS) rows.push(...(await Promise.all(row.filter(isWanted).map(runPart))))

const table = [
  '| Part | Measured | Time | Command | Result |',
  '|---|---|---|---|---|',
  ...rows.map(({ name, command, minutes, numbers, isGood, remarks }) => {
    // A line in the command would end its cell.
    const code = `\`${command.replaceAll('|', '\\|')}\``
    const cells = [name, numbers.join(', ') || '–', `${minutes.toFixed(1)} min`, code]
    const result = isGood ? ['Pass', ...remarks].join('. **But:** ') : '**Fail**'
    return `| ${cells.join(' | ')} | ${result} |`
  }),
].join('\n')
console.log(`\n${table}\n`)
if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${table}\n`)

for (const { name, remarks } of rows.filter((it) => it.isGood && it.remarks.length > 0)) {
  const text = `${name}: ${remarks.join(', ')}`
  // GitHub shows a line that begins like this on the page of the run.
  console.log(
    process.env.GITHUB_ACTIONS ? `::warning title=Look at this::${text}` : `Look at this. ${text}`,
  )
}

const failed = rows.filter((it) => !it.isGood)
if (failed.length > 0) {
  console.error(`Not as it should be: ${failed.map(({ name }) => name).join(', ')}`)
  process.exit(1)
}
console.log(wanted.length > 0 ? 'These parts pass.' : 'The whole office passes.')

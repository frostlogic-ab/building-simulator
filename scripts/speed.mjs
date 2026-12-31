// Compares how long a step of the complete office takes in the core with how long it took before, on
// this computer. When a step takes 20% longer, it says so in a warning, and does not fail.
//
//   node scripts/speed.mjs                  what is here, compared with `main`
//   node scripts/speed.mjs --base HEAD^     compared with another commit
//   node scripts/speed.mjs --week           a week of the office in batch, which must take less than
//                                           20 minutes
//
// Both are built here, and run in turns. The time of a run is only good to a few percent, and other
// programs make it longer, never shorter. So the shortest of each counts.

import { spawnSync } from 'node:child_process'
import { appendFileSync, existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { parseArgs } from 'node:util'
import { compared, lowest, tableOf } from './speed-of-runs.mjs'

/** How often each of the two runs. */
const RUNS = 3
/** From the spec: a long test in batch has to end within this many minutes. */
const LONGEST_WEEK = 20

const root = join(import.meta.dirname, '..')
const onGitHub = process.env.GITHUB_ACTIONS === 'true'

const { values } = parseArgs({
  options: { base: { type: 'string', default: 'main' }, week: { type: 'boolean', default: false } },
})
const own = mkdtempSync(join(tmpdir(), 'bsim-speed-'))
try {
  process.exitCode = values.week ? week() : compare(values.base)
} finally {
  rmSync(own, { recursive: true, force: true, maxRetries: 10 })
}

function run(command, args, options = {}) {
  const { status, stdout, error } = spawnSync(command, args, {
    cwd: root,
    encoding: 'utf8',
    maxBuffer: 2 ** 28,
    stdio: ['ignore', 'pipe', 'inherit'],
    ...options,
  })
  if (error) throw error
  if (status !== 0) throw new Error(`${command} ${args.join(' ')} failed with ${status}`)
  return stdout ?? ''
}

/** Builds the program `name` of the core in `folder`, and returns where it is. */
function build(folder, name, ...what) {
  const args = [...what, '-p', 'bsim-core', '--message-format', 'json-render-diagnostics']
  // Each folder has its own `target/`: with a shared one, Cargo can give the program of the other.
  const env = { ...process.env, CARGO_TARGET_DIR: join(folder, 'target') }
  const program = run('cargo', args, { cwd: folder, env })
    .split('\n')
    .filter((line) => line.startsWith('{'))
    .map((line) => JSON.parse(line))
    // A bench comes with the programs of the core.
    .find((it) => it.executable && it.target.name === name)
  if (!program) throw new Error(`Cargo did not say where ${name} is`)
  return program.executable
}

function compare(base) {
  const before = join(own, 'before')
  run('git', ['worktree', 'add', '--detach', before, base])
  try {
    if (!existsSync(join(before, 'core/benches/office.rs'))) {
      console.log(`${base} cannot measure the office yet, so there is nothing to compare with.`)
      return 0
    }
    const bench = ['office', 'bench', '--no-run', '--bench', 'office']
    const programs = { before: build(before, ...bench), after: build(root, ...bench) }
    const runs = { before: [], after: [] }
    for (let i = 0; i < RUNS; i++) {
      for (const [name, folder] of [
        ['before', before],
        ['after', root],
      ]) {
        const file = join(own, 'speed.json')
        // It fails when a step takes too long for 60x, which the comparison says too.
        const { error } = spawnSync(programs[name], ['--hours', '1', '--json', file], {
          cwd: join(folder, 'core'),
          stdio: ['ignore', 'ignore', 'inherit'],
        })
        if (error) throw error
        if (!existsSync(file)) throw new Error(`the bench of ${folder} measured nothing`)
        runs[name].push(JSON.parse(readFileSync(file, 'utf8')))
        rmSync(file)
      }
    }
    const [was, is] = [lowest(runs.before), lowest(runs.after)]
    tell(`### One step of \`templates/office\`\n\n${tableOf(was, is)}`)
    for (const warning of compared(was, is)) {
      console.log(onGitHub ? `::warning title=Slower steps::${warning}` : `Warning: ${warning}`)
    }
    return 0
  } finally {
    run('git', ['worktree', 'remove', '--force', before])
  }
}

function week() {
  const program = build(root, 'bsim-core', 'build', '--release', '--bin', 'bsim-core')
  const out = join(own, 'week.csv')
  const start = performance.now()
  run(program, ['run', 'templates/office', '--batch', '--days', '7', '--out', out])
  const minutes = (performance.now() - start) / 60_000
  const speed = (7 * 24 * 60) / minutes
  tell(`A week of \`templates/office\` in batch took ${minutes.toFixed(1)} minutes: ${speed.toFixed(0)}x.`)
  if (minutes < LONGEST_WEEK) return 0
  const message = `A week in batch must take less than ${LONGEST_WEEK} minutes`
  console.error(onGitHub ? `::error::${message}` : message)
  return 1
}

/** Also puts it on the page of the run on GitHub. */
function tell(text) {
  console.log(text)
  const page = process.env.GITHUB_STEP_SUMMARY
  if (page) appendFileSync(page, `${text}\n\n`)
}

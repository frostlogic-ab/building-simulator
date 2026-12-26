// Runs every template for a week from each of its saved moments, with its BMS, and checks that the
// heat adds up and that each room stays at normal temperatures.
//
//   node tests/templates/run.mjs                      a week from each saved moment
//   node tests/templates/run.mjs --days 1             a day from each
//   node tests/templates/run.mjs --templates FOLDER   the templates in another folder
//
// It finds the templates by itself: each folder in `templates/`. What is normal is in the
// `normal_temperatures` of their `template.json`. It builds the core and the BMS first if needed.

import { spawn, spawnSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { existsSync } from 'node:fs'
import { mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises'
import { availableParallelism, tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { parseArgs } from 'node:util'

const root = join(import.meta.dirname, '../..')

/** How long a program may take to say where it can be reached, in milliseconds. */
const TIME_TO_START = 60_000

const program = (name) =>
  join(root, 'target/release', process.platform === 'win32' ? `${name}.exe` : name)
const newKey = () => randomBytes(32).toString('base64url')
const readJson = async (file) => JSON.parse(await readFile(file, 'utf8'))

/** The programs that run now, so that none is left behind. */
const running = new Set()
process.on('exit', () => running.forEach((it) => it.kill('SIGKILL')))

/** Starts a program and gives it the lines that it reads first. */
function start(name, args, input, userFolder) {
  // Nothing of the person who runs this, such as own templates and own equipment.
  const env = { ...process.env, BSIM_USER_FOLDER: userFolder }
  const child = spawn(program(name), args, { env, windowsHide: true })
  running.add(child)
  const started = { child, lines: [], errors: '' }
  child.stderr.setEncoding('utf8').on('data', (text) => (started.errors += text))
  createInterface(child.stdout).on('line', (line) => started.lines.push(line))
  // It may end before it has read them. `ended` then says why.
  child.stdin.on('error', () => undefined)
  child.stdin.write(input.map((line) => `${line}\n`).join(''))
  started.ended = new Promise((done) => {
    child.on('error', (error) => {
      started.errors += error.message
      done(null)
    })
    // After `exit`, when all that it has printed has come.
    child.on('close', done)
  }).finally(() => running.delete(child))
  started.why = () => started.errors.trim() || `${name} has ended`
  return started
}

/** Waits until `look` finds something in what a program has printed. */
async function hear(started, what, look) {
  const begun = performance.now()
  let hasEnded = false
  void started.ended.then(() => (hasEnded = true))
  for (;;) {
    const found = look(started.lines)
    if (found) return found
    if (hasEnded) throw new Error(started.why())
    if (performance.now() - begun > TIME_TO_START) throw new Error(`the core did not say ${what}`)
    await new Promise((done) => setTimeout(done, 5))
  }
}

/** Where a copy can start from: the saved moments, and what to choose to get each. */
export function startsOf(template) {
  const starts = (template.options ?? []).flatMap((option) =>
    (option.kind?.choice?.choices ?? [])
      .filter((it) => it.moment)
      .map(({ id, moment }) => ({ name: id, moment, options: { [option.id]: id } })),
  )
  if (starts.length > 0) return starts
  return template.moment ? [{ name: 'start', moment: template.moment, options: {} }] : []
}

/** Copies a template once for each start, over the local API, as the app does. */
async function makeCopies(folder, id, starts, to) {
  const key = newKey()
  const ports = ['--modbus-port', '0', '--bacnet-port', '0', '--link-port', '0']
  const args = ['serve', join(folder, id), '--templates', folder, ...ports]
  const core = start('bsim-core', args, [key], join(to, 'user'))
  let socket
  try {
    const port = await hear(core, 'where its local API is', ([line]) => line)
    socket = new WebSocket(`ws://127.0.0.1:${port}`, ['building-simulator', key])
    return await new Promise((done, fail) => {
      const copies = []
      const next = () => {
        if (copies.length === starts.length) return done(copies)
        const { name, options } = starts[copies.length]
        const command = { type: 'copy-template', template: id, folder: join(to, name), options }
        socket.send(JSON.stringify({ id: copies.length, command }))
      }
      socket.addEventListener('open', next)
      socket.addEventListener('close', () => fail(new Error('the core has closed the connection')))
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data)
        if (message.type === 'refused') fail(new Error(`it cannot be copied: ${message.reason}`))
        if (message.type !== 'template-copied') return
        copies.push({ folder: message.folder, moment: message.moment })
        next()
      })
    })
  } finally {
    socket?.close()
    // It ends by itself then.
    core.child.stdin.end()
    await core.ended
  }
}

/** Tells the BMS where the devices are, because each has got a port that was free. */
async function writeAddresses(project, core) {
  const devices = join(project, 'devices')
  const files = (await readdir(devices)).filter((it) => it.endsWith('.json'))
  const lists = await Promise.all(files.map((it) => readJson(join(devices, it))))
  // For example `ahu-1 modbus-tcp 127.0.0.1:5021`.
  const portOf = (lines, id) => {
    const start = `${id} modbus-tcp 127.0.0.1:`
    return Number(lines.find((it) => it.startsWith(start))?.slice(start.length))
  }
  const missing = (lines) => lists.map((it) => it.device).filter((id) => !portOf(lines, id))
  await hear(core, `where the devices of the BMS are`, (lines) => missing(lines).length === 0)
  for (const [index, list] of lists.entries()) {
    const text = JSON.stringify({ ...list, port: portOf(core.lines, list.device) })
    await writeFile(join(devices, files[index]), text)
  }
}

/** Runs a copy with its BMS as fast as possible, and returns the report of the core. */
async function runCopy({ folder, moment }, days, userFolder) {
  const project = join(folder, 'bms')
  if (!existsSync(join(project, 'project.json'))) throw new Error('it has no BMS in bms/')
  const key = newKey()
  const file = `${folder}-report.json`
  const args = ['run', folder, '--batch', '--days', String(days), '--moment', moment]
  const ports = ['--modbus-port', '0', '--bacnet-port', '0', '--link-port', '0']
  args.push('--followers', ...ports, '--report', file)
  const core = start('bsim-core', args, [key], userFolder)
  let bms
  try {
    const port = await hear(core, 'where to follow its time', ([line]) => line)
    await writeAddresses(project, core)
    bms = start('bsim-bms', ['run', project, '--follow', port], [key], userFolder)
    // Without it, the core would wait for a long time before it gives up.
    void bms.ended.then(() => core.child.kill())
    const code = await core.ended
    if (bms.child.exitCode !== null) throw new Error(`the BMS has ended: ${bms.why()}`)
    if (code !== 0) throw new Error(core.why())
    const silent = bms.lines.filter((it) => /^[^ /]+: silent/.test(it))
    if (silent.length > 0) throw new Error(`the BMS could not reach a device: ${silent[0]}`)
    return await readJson(file)
  } finally {
    core.child.kill()
    bms?.child.kill()
    await Promise.all([core.ended, bms?.ended])
  }
}

const degrees = (value) => (value === null ? 'no number' : `${value.toFixed(1)} °C`)
const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday']
/** For example `Monday 2026-01-19 13:00`. The simulated time has no time zone. */
const dateTime = (text) =>
  `${DAYS[new Date(`${text}Z`).getUTCDay()]} ${text.slice(0, 16).replace('T', ' ')}`

/**
 * Everything that is wrong in the report of a run. `limits` has those of each room, by its id.
 * `hasCables` says whether the building has any, so that electricity must have come in.
 */
export function problemsIn(report, limits, hasCables = false) {
  const problems = report.energy.wrong.map((it) => `the heat does not add up in ${it}`)
  // A number that is none is null in JSON, and so is that of a building without a supply.
  if (hasCables && !(report.energy.electricity_kwh > 0)) {
    problems.push('it has cables, but no electricity came in from a supply')
  }
  for (const { id, name, hours } of report.rooms) {
    const normal = limits?.[id]
    if (!normal) {
      problems.push(`${name} (${id}) has no normal_temperatures in template.json`)
      continue
    }
    const { min_c: min, max_c: max } = normal
    // A temperature that is no number is null in JSON, and never normal.
    const beyond = ({ mean_c: it }) => (it === null ? Infinity : Math.max(min - it, it - max))
    const outside = hours.filter((it) => beyond(it) > 0)
    if (outside.length === 0) continue
    const worst = outside.reduce((a, b) => (beyond(b) > beyond(a) ? b : a))
    const count = outside.length === 1 ? '1 hour' : `${outside.length} hours`
    problems.push(
      `${name} (${id}) is outside ${min} to ${max} °C for ${count}, ` +
        `the first from ${dateTime(outside[0].from)} with ${degrees(outside[0].mean_c)}, ` +
        `the worst from ${dateTime(worst.from)} with ${degrees(worst.mean_c)}`,
    )
  }
  return problems
}

/** The report of a run, as lines for people. */
function describe(report, limits) {
  const { energy, rooms, steps, took_s: took } = report
  const kwh = (it) => `${it.toFixed(1)} kWh`
  const lines = [
    `  From ${dateTime(report.from)} to ${dateTime(report.to)}`,
    `  Energy balance: ${kwh(energy.in_kwh)} in, ${kwh(energy.out_kwh)} out, ` +
      `${kwh(energy.stored_kwh)} more stored. Missing: ${energy.missing_percent.toFixed(4)}% ` +
      `(at most ${energy.allowed_percent}%)`,
    ...(energy.electricity_kwh === null
      ? []
      : [`  Of what came in, ${kwh(energy.electricity_kwh)} was electricity from the supply`]),
    `  Time per step: ${((took / steps) * 1000).toFixed(3)} ms with the BMS, ` +
      `${took.toFixed(0)} s for ${steps} steps`,
  ]
  const table = rooms.map(({ id, name, hours }) => {
    const known = hours.filter((it) => it.mean_c !== null)
    const pick = (better) => known.reduce((a, b) => (better(b.mean_c, a.mean_c) ? b : a), known[0])
    const show = (it) => (it ? `${degrees(it.mean_c)}, ${dateTime(it.from)}` : 'no number')
    const normal = limits?.[id]
    const range = normal ? `${normal.min_c} to ${normal.max_c} °C` : 'none'
    return [name, show(pick((a, b) => a < b)), show(pick((a, b) => a > b)), range]
  })
  const all = [['Room', 'Coldest hour', 'Warmest hour', 'Limits'], ...table]
  const widths = all[0].map((_, column) => Math.max(...all.map((row) => row[column].length)))
  const inColumns = (row) => row.map((cell, column) => cell.padEnd(widths[column])).join('  ')
  lines.push(...all.map((row) => `    ${inColumns(row).trimEnd()}`))
  return lines
}

/** Reads a template and copies it. The error says why it cannot be tested. */
async function prepare(folder, id, to) {
  const file = join(folder, id, 'template.json')
  if (!existsSync(file)) throw new Error('it has no template.json')
  const template = await readJson(file)
  const starts = startsOf(template)
  if (starts.length === 0) throw new Error('it has no saved moment to start from')
  const copies = await makeCopies(folder, id, starts, to)
  return starts.map(({ name, moment }, index) => {
    const normal = template.normal_temperatures?.find((it) => it.moment === moment)
    return { name: `${id}, ${name}`, copy: copies[index], limits: normal?.rooms }
  })
}

/** Does `work` for each of `items`, only some at a time, and gives the results in their order. */
async function inTurns(items, atOnce, work) {
  const results = []
  const left = items.entries()
  const worker = async () => {
    for (const [index, item] of left) results[index] = await work(item)
  }
  await Promise.all(Array.from({ length: atOnce }, worker))
  return results
}

/** Tests all templates in `folder`, prints the reports, and returns the problems. */
async function testAll(folder, days) {
  const entries = await readdir(folder, { withFileTypes: true })
  const ids = entries.filter((it) => it.isDirectory() && !it.name.startsWith('.'))
  if (ids.length === 0) return [`there are no templates in ${folder}`]
  const problems = []
  const temporary = await mkdtemp(join(tmpdir(), 'bsim-templates-'))
  try {
    const runs = []
    for (const { name: id } of ids) {
      try {
        runs.push(...(await prepare(folder, id, join(temporary, id))))
      } catch (error) {
        problems.push(`${id}: ${error.message}`)
      }
    }
    // The core and the BMS of a run take turns, so each run needs one processor.
    const atOnce = Math.max(1, availableParallelism() - 1)
    const found = await inTurns(runs, atOnce, async ({ name, copy, limits }) => {
      try {
        const report = await runCopy(copy, days, join(temporary, 'user'))
        console.log([`\n${name}`, ...describe(report, limits)].join('\n'))
        const { connections } = await readJson(join(copy.folder, 'connections.json'))
        const hasCables = connections.some(({ medium }) => medium === 'electricity')
        return problemsIn(report, limits, hasCables).map((it) => `${name}: ${it}`)
      } catch (error) {
        return [`${name}: ${error.message}`]
      }
    })
    problems.push(...found.flat())
    console.log(`\nTemplates: ${ids.length}. Runs: ${runs.length}, simulated days in each: ${days}`)
  } finally {
    // Windows may hold on to a file for a moment after its program has ended.
    await rm(temporary, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
  }
  return problems
}

function build() {
  const args = ['build', '--release', '--package=bsim-core', '--package=bsim-bms']
  const { status, error } = spawnSync('cargo', args, { cwd: root, stdio: 'inherit' })
  if (status === 0) return
  console.error(`Cannot build the core and the BMS: ${error?.message ?? 'see above'}`)
  process.exit(1)
}

if (import.meta.main) {
  const { values } = parseArgs({
    options: {
      days: { type: 'string', default: '7' },
      templates: { type: 'string', default: join(root, 'templates') },
    },
  })
  const days = Number(values.days)
  if (!Number.isInteger(days) || days < 1) {
    console.error('--days must be a whole number from 1')
    process.exit(2)
  }
  build()
  const problems = await testAll(resolve(values.templates), days)
  for (const problem of problems) {
    const onGitHub = process.env.GITHUB_ACTIONS === 'true'
    console.error(onGitHub ? `::error::${problem}` : `\nWRONG: ${problem}`)
  }
  if (problems.length > 0) process.exit(1)
  console.log('All templates are as they should be.')
}

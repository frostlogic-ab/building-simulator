// Tests the examples. Build the core first, with `cargo build -p bsim-core`.
//
//   node examples/test.mjs
//
// It needs Python and a C compiler: examples/README.md says which. It builds the C example with the
// command that is there, in a copy, so nothing is written to this folder.

import assert from 'node:assert/strict'
import { execFile, spawn, spawnSync } from 'node:child_process'
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { createInterface } from 'node:readline'
import { after, before, describe, test } from 'node:test'
import { promisify } from 'node:util'

const SETPOINT = 21
const isWindows = process.platform === 'win32'
const root = join(import.meta.dirname, '..')
const core = join(root, 'target/debug', isWindows ? 'bsim-core.exe' : 'bsim-core')
// As the README says for macOS.
const python = isWindows ? 'python' : 'python3'

const languages = {
  Python: {
    folder: 'python/smart_heater/smart-heater-python',
    command: (folder) => [python, join(folder, 'smart_heater.py')],
  },
  C: {
    folder: 'c/smart_heater/smart-heater-c',
    command: (folder) => [join(folder, isWindows ? 'smart_heater.exe' : 'smart_heater')],
  },
}
const both = Object.keys(languages)

let work
before(() => {
  assert.ok(existsSync(core), 'Run `cargo build -p bsim-core` first.')
  work = mkdtempSync(join(tmpdir(), 'bsim-examples-'))
  for (const { folder } of Object.values(languages)) {
    cpSync(join(import.meta.dirname, folder), join(work, basename(folder)), { recursive: true })
  }
  const file = join(work, 'smart-heater-python/equipment.json')
  writeFileSync(file, readFileSync(file, 'utf8').replace('"python"', JSON.stringify(python)))
  buildC(join(work, 'smart-heater-c'))
})
after(() => rmSync(work, { recursive: true, force: true, maxRetries: 10 }))

function buildC(cwd) {
  let command = 'cc -o smart_heater smart_heater.c'
  if (isWindows) {
    command = 'cl smart_heater.c'
    // The Developer Command Prompt has it. In any other terminal, do what that one does.
    if (spawnSync('where', ['cl']).status !== 0) {
      command = `call "${developerCommandPrompt()}" >nul && ${command}`
    }
  }
  const { status, stdout, stderr } = spawnSync(command, { cwd, shell: true, encoding: 'utf8' })
  assert.equal(status, 0, `${command}\n${stdout}${stderr}`)
  assert.doesNotMatch(stdout + stderr, /warning/i)
}

function developerCommandPrompt() {
  const programs = process.env['ProgramFiles(x86)'] ?? 'C:/Program Files (x86)'
  const vswhere = join(programs, 'Microsoft Visual Studio/Installer/vswhere.exe')
  const tools = 'Microsoft.VisualStudio.Component.VC.Tools.x86.x64'
  const options = ['-latest', '-products', '*', '-requires', tools, '-property', 'installationPath']
  const { stdout } = spawnSync(vswhere, options, { encoding: 'utf8' })
  assert.ok(stdout?.trim(), 'There is no C compiler. examples/README.md says how to get one.')
  return join(stdout.trim(), 'VC/Auxiliary/Build/vcvars64.bat')
}

/** Runs a day in January with one heater in a room without ventilation, at -10 °C outdoors. */
async function runInBuilding(language) {
  const type = basename(languages[language].folder)
  const building = join(work, `building-${type}`)
  mkdirSync(building)
  for (const name of ['building', 'constructions', 'rooms']) {
    cpSync(join(root, `buildings/one-room/${name}.json`), join(building, `${name}.json`))
  }
  const heater = {
    id: 'heater-1',
    name: 'Smart heater',
    type,
    room: 'room-1',
    position: { x_m: 6, y_m: 1, z_m: 0 },
    sizes: { power: { value: 2, unit: 'kW' } },
  }
  writeFileSync(join(building, 'connections.json'), '{ "connections": [] }')
  writeFileSync(join(building, 'equipment.json'), JSON.stringify({ equipment: [heater] }))

  // Not the folder of the person who runs this, where the permissions are.
  const env = { ...process.env, BSIM_USER_FOLDER: join(work, `user-${type}`) }
  const run = (...options) =>
    promisify(execFile)(core, [...options, '--equipment', join(work, type)], { env })
  await run('allow', building, '--yes')
  const out = join(work, `${type}.csv`)
  const points = 'heater-1/room-temperature:true,heater-1/heater:commanded'
  const options = ['--batch', '--days', '1', '--interval', '60', '--record', points, '--out', out]
  await run('run', building, ...options)
  const [, ...lines] = readFileSync(out, 'utf8').trim().split(/\r?\n/)
  return lines.map((line) => {
    const [time, room, heater] = line.split(',')
    return { time, room: Number(room), heater: Number(heater) }
  })
}

/** Plays the simulator: starts the program, sends it `messages`, and gives its answers. */
async function answersOf(language, messages) {
  const server = createServer()
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const env = { ...process.env, BSIM_LINK_PORT: String(server.address().port) }
  const [program, ...options] = languages[language].command(
    join(work, basename(languages[language].folder)),
  )
  const child = spawn(program, options, { env, stdio: ['ignore', 'inherit', 'pipe'] })
  let errors = ''
  child.stderr.setEncoding('utf8').on('data', (text) => (errors += text))
  const ended = new Promise((resolve, reject) => {
    child.on('error', reject)
    child.on('close', resolve)
  })
  try {
    const socket = await Promise.race([
      new Promise((resolve) => server.once('connection', resolve)),
      ended.then((code) => assert.fail(`${language} ended with ${code}: ${errors}`)),
    ])
    const lines = createInterface(socket)[Symbol.asyncIterator]()
    const answers = []
    for (const message of messages) {
      socket.write(`${JSON.stringify(message)}\n`)
      if (message.type === 'error') continue
      const { value, done } = await lines.next()
      assert.ok(!done, `${language} did not answer ${JSON.stringify(message)}: ${errors}`)
      answers.push(JSON.parse(value))
    }
    assert.equal(await ended, 0, errors)
    return { answers, errors }
  } finally {
    child.kill()
    server.close()
  }
}

/** Compilers may round the last digit in different ways, for example on Apple Silicon. */
function assertSame(commands, others) {
  assert.equal(commands.length, others.length)
  commands.forEach((command, index) => {
    const other = others[index]
    assert.ok(Math.abs(command - other) < 1e-6, `${command} and ${other} % in row ${index}`)
  })
}

describe('in a building', { timeout: 120_000 }, () => {
  let runs
  before(async () => {
    const all = await Promise.all(both.map(runInBuilding))
    runs = Object.fromEntries(both.map((language, index) => [language, all[index]]))
  })

  for (const language of both) {
    test(`${language} holds the room at the setpoint ± 0.3 °C`, () => {
      const rows = runs[language]
      assert.equal(rows.length, 24 * 60 + 1)
      const rooms = rows.map((row) => row.room)
      const [low, high] = [Math.min(...rooms), Math.max(...rooms)]
      console.log(`${language}: ${low.toFixed(2)} to ${high.toFixed(2)} °C`)
      assert.ok(low >= SETPOINT - 0.3 && high <= SETPOINT + 0.3, `${low} to ${high} °C`)
      // The room would be colder without it.
      assert.ok(rows.some((row) => row.heater > 10))
    })
  }

  test('both give the same commands all day', () => {
    const commands = (language) => runs[language].map((row) => row.heater)
    assertSame(commands('C'), commands('Python'))
  })
})

test('both give the same commands for the same inputs', { timeout: 30_000 }, async () => {
  const start = Date.UTC(2026, 0, 12)
  // Far too cold, a slow way up past the setpoint, far too warm, and back.
  const rooms = [-5, 0, 15.5, 20.95]
  for (let round = 0; round < 600; round++) rooms.push(21 + Math.sin(round / 60) * 1.7)
  rooms.push(50, 21, 1e-7, 20.9)
  const steps = rooms.map((room, index) => ({
    type: 'step',
    time_ms: start + index * 1000,
    sensors: { power: 0.4, 'room-temperature': room },
    positions: { heater: 20 },
  }))
  const again = steps.slice(0, 100)
  const messages = [
    { type: 'hello', version: 1, equipment: 'heater-1', step_s: 1, sensors: [], actuators: [] },
    ...steps,
    { type: 'error', field: 'actuators.heater', message: 'said by "the test": {' },
    { type: 'reset' },
    ...again,
    { type: 'stop' },
  ]
  const [one, other] = await Promise.all(both.map((language) => answersOf(language, messages)))

  for (const { answers, errors } of [one, other]) {
    assert.deepEqual(answers[0], { type: 'ready', version: 1 })
    assert.deepEqual(answers.at(-1), { type: 'done' })
    assert.deepEqual(answers[steps.length + 1], { type: 'done' })
    assert.match(errors, /did not accept the answer/)
  }
  const commands = ({ answers }) =>
    answers.filter((it) => it.type === 'commands').map((it) => it.actuators.heater)
  const [first, second] = [commands(one), commands(other)]
  assert.equal(first.length, steps.length + again.length)
  assertSame(second, first)
  // It has been at both ends and between them, and a reset makes it forget.
  assert.ok(first.includes(0) && first.includes(100) && first.some((it) => it > 1 && it < 99))
  assert.deepEqual(first.slice(steps.length), first.slice(0, again.length))
})

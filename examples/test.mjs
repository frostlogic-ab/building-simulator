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
import { connect, createServer } from 'node:net'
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
// The one in Python, which is a Modbus server too.
const MODBUS = 'Python with Modbus'
languages[MODBUS] = {
  folder: 'python/smart_heater_modbus/smart-heater-modbus',
  command: (folder) => [python, join(folder, 'smart_heater.py')],
}
/** Where it listens in this test. A building of the person who runs this may have the usual port. */
let modbusPort

let work
before(async () => {
  assert.ok(existsSync(core), 'Run `cargo build -p bsim-core` first.')
  work = mkdtempSync(join(tmpdir(), 'bsim-examples-'))
  for (const { folder } of Object.values(languages)) {
    cpSync(join(import.meta.dirname, folder), join(work, basename(folder)), { recursive: true })
  }
  modbusPort = await freePort()
  for (const file of [
    'smart-heater-python/equipment.json',
    'smart-heater-modbus/equipment.json',
    'smart-heater-modbus/smart_heater.py',
  ]) {
    const path = join(work, file)
    const text = readFileSync(path, 'utf8').replace('"python"', JSON.stringify(python))
    writeFileSync(path, text.replace('5101', String(modbusPort)))
  }
  buildC(join(work, 'smart-heater-c'))
})
after(() => rmSync(work, { recursive: true, force: true, maxRetries: 10 }))

async function freePort() {
  const server = createServer()
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address()
  await new Promise((resolve) => server.close(resolve))
  return port
}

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

/**
 * Plays the simulator: starts the program, sends it `messages`, and gives its answers. A message can
 * also be a function, which is called when it is its turn.
 */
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
      if (typeof message === 'function') {
        await message()
        continue
      }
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
    const names = [...both, MODBUS]
    const all = await Promise.all(names.map(runInBuilding))
    runs = Object.fromEntries(names.map((language, index) => [language, all[index]]))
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

  test('all give the same commands all day', () => {
    const commands = (language) => runs[language].map((row) => row.heater)
    assertSame(commands('C'), commands('Python'))
    assertSame(commands(MODBUS), commands('Python'))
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

test('the two in Python have the same helper', () => {
  const read = (language) =>
    readFileSync(join(import.meta.dirname, languages[language].folder, 'equipment_link.py'), 'utf8')
  assert.equal(read(MODBUS), read('Python'))
})

/** Sends one request to the program with Modbus, and gives the answer. Both are in hex. */
async function ask(request) {
  const data = Buffer.from(request.replaceAll(' ', ''), 'hex')
  const head = Buffer.from([0x12, 0x34, 0, 0, 0, data.length + 1, 9])
  const socket = connect(modbusPort, '127.0.0.1')
  // In two parts, as a network may deliver it.
  socket.write(head)
  setTimeout(() => socket.write(data), 20)
  let answer = Buffer.alloc(0)
  for await (const part of socket) {
    answer = Buffer.concat([answer, part])
    if (answer.length >= 6 && answer.length >= 6 + answer.readUInt16BE(4)) break
  }
  assert.equal(answer.subarray(0, 5).toString('hex'), '1234000000')
  assert.equal(answer[6], 9)
  return answer
    .subarray(7)
    .toString('hex')
    .replace(/..(?=.)/g, '$& ')
}

test('the Modbus server gives and takes registers', { timeout: 30_000 }, async () => {
  const step = (room) => ({
    type: 'step',
    time_ms: Date.UTC(2026, 0, 12),
    sensors: { power: 0.41, 'room-temperature': room },
    positions: {},
  })
  const answers = async (expected) => {
    for (const [request, answer] of expected) {
      assert.equal(await ask(request), answer, `the answer to ${request}`)
    }
  }
  const messages = [
    { type: 'hello', version: 1, equipment: 'heater-1', step_s: 1, sensors: [], actuators: [] },
    step(21),
    () =>
      answers([
        // 21.0 °C, 0.41 kW and 0 %, and the setpoint of 21.0 °C.
        ['04 0000 0003', '04 06 00 d2 00 29 00 00'],
        ['03 0000 0001', '03 02 00 d2'],
        // 25.0 °C, and then 26.0 °C with the function for several registers.
        ['06 0000 00fa', '06 00 00 00 fa'],
        ['03 0000 0001', '03 02 00 fa'],
        ['10 0000 0001 02 0104', '10 00 00 00 01'],
        ['03 0000 0001', '03 02 01 04'],
        // Below the range, above it, below zero, and in a register that is not there.
        ['06 0000 0031', '86 03'],
        ['06 0000 012d', '86 03'],
        ['06 0000 ffff', '86 03'],
        ['06 0001 00d2', '86 02'],
        ['10 0000 0002 04 00d2 00d2', '90 02'],
        ['04 0002 0002', '84 02'],
        // No register, more than there is data for, and a function that it does not have.
        ['03 0000 0000', '83 03'],
        ['10 0000 0001 02 01', '90 03'],
        ['01 0000 0001', '81 01'],
      ]),
    step(21),
    // Nothing of what was refused is there. The heater is at 100 %.
    () =>
      answers([
        ['03 0000 0001', '03 02 01 04'],
        ['04 0002 0001', '04 02 03 e8'],
      ]),
    { type: 'stop' },
  ]
  const { answers: said, errors } = await answersOf(MODBUS, messages)
  assert.deepEqual(
    said.filter((it) => it.type === 'commands').map((it) => it.actuators.heater),
    [0, 100],
  )
  assert.equal(errors, '')
})

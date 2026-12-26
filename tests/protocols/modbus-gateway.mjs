// Runs an unrelated Modbus client, pymodbus, against the 40 devices behind the gateway of
// buildings/modbus-gateway. Build the core first, with `cargo build -p bsim-core`.
//
//   node tests/protocols/modbus-gateway.mjs
//
// It needs uv, which gets Python and pymodbus by itself: https://docs.astral.sh/uv/

import assert from 'node:assert/strict'
import { execFile, execFileSync, spawn } from 'node:child_process'
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { after, before, test } from 'node:test'
import { promisify } from 'node:util'

const root = join(import.meta.dirname, '../..')
const core = join(
  root,
  'target/debug',
  process.platform === 'win32' ? 'bsim-core.exe' : 'bsim-core',
)
const folder = join(root, 'buildings/modbus-gateway')
const client = join(import.meta.dirname, 'modbus_gateway_client.py')
const TIME = { timeout: 180_000 }
const KEY = 'a-key-for-tests-with-40-characters-in-it'
const COUNT = 40
const UNITS = Array.from({ length: COUNT }, (_, index) => index + 1)

/** The address list of each device behind the gateway, by its unit number. */
const lists = new Map()
/** What the client saw. */
let seen
/** What each setpoint is in the building afterwards. */
let setpoints
let building
let files

before(async () => {
  assert.ok(existsSync(core), 'Run `cargo build -p bsim-core` first.')
  const options = ['--protocol', 'modbus-tcp', '--format', 'json']
  const exported = execFileSync(core, ['addresses', folder, ...options], { encoding: 'utf8' })

  // Another building may run on this computer.
  const names = ['modbus', 'bacnet', 'opcua', 'link']
  const ports = names.flatMap((name) => [`--${name}-port`, '0'])
  files = mkdtempSync(join(tmpdir(), 'modbus-gateway-'))
  building = spawn(core, ['serve', folder, ...ports], {
    stdio: ['pipe', 'pipe', 'inherit'],
    // The settings of whoever runs this stay as they are.
    env: { ...process.env, BSIM_USER_FOLDER: join(files, 'user') },
  })
  building.stdin.write(`${KEY}\n`)
  const { api, port } = await portsOf(building)
  for (const list of JSON.parse(exported))
    if (list.gateway === 'gateway-1') lists.set(list.unit_number, { ...list, port })

  const addresses = join(files, 'addresses.json')
  writeFileSync(addresses, JSON.stringify([...lists.values()]))
  const run = ['run', '--quiet', '--locked', '--script', client, addresses]
  const { stdout } = await promisify(execFile)('uv', run, { encoding: 'utf8', ...TIME })
  seen = JSON.parse(stdout)
  setpoints = await setpointsIn(api)
}, TIME)

after(async () => {
  if (building && building.exitCode === null) {
    const ended = new Promise((resolve) => building.once('exit', resolve))
    // It ends by itself then.
    building.stdin.end()
    await ended
  }
  if (files) rmSync(files, { recursive: true })
})

/** The port of the local API, which comes first, and the one that all units share. */
async function portsOf(program) {
  let api
  const found = new Map()
  for await (const line of createInterface(program.stdout)) {
    api ??= line
    const [, port, unit] = / modbus-tcp 127\.0\.0\.1:(\d+) unit (\d+)$/.exec(line) ?? []
    if (unit) found.set(Number(unit), Number(port))
    if (found.size === COUNT) break
  }
  assert.equal(found.size, COUNT, 'The core ended before it said where the devices are.')
  assert.equal(new Set(found.values()).size, 1, 'They have more than one port.')
  return { api, port: found.get(1) }
}

/** What the app would see: the setpoint of each room unit, by its unit number. */
async function setpointsIn(api) {
  const socket = new WebSocket(`ws://127.0.0.1:${api}`, ['building-simulator', KEY])
  try {
    const points = await new Promise((resolve, reject) => {
      socket.onerror = () => reject(new Error('The local API does not answer.'))
      socket.onmessage = ({ data }) => {
        const message = JSON.parse(data)
        if (message.type === 'state') resolve(message.points)
      }
    })
    return UNITS.map((unit) => points[`room-unit-${unit}/setpoint`]?.commanded)
  } finally {
    socket.close()
  }
}

test('each of the 40 devices has a unit number at the same port', () => {
  assert.deepEqual(
    [...lists.keys()].sort((a, b) => a - b),
    UNITS,
  )
  for (const unit of UNITS) assert.equal(lists.get(unit).device, `room-unit-${unit}`)
})

test('the client reads every point of each device', () => {
  assert.equal(Object.keys(seen.units).length, COUNT)
  for (const unit of UNITS) {
    const { before } = seen.units[unit]
    const names = lists.get(unit).points.map(({ point }) => point)
    assert.deepEqual(Object.keys(before), names)
    const text = `unit ${unit}: ${JSON.stringify(before)}`
    assert.ok(before['room-temperature'] > 15 && before['room-temperature'] < 25, text)
    assert.equal(before.setpoint, 21, text)
  }
})

test('the client writes to each device, and to no other', () => {
  const expected = UNITS.map((unit) => 15 + unit / 10)
  assert.deepEqual(
    UNITS.map((unit) => seen.units[unit].after),
    expected,
  )
  // The building has the same values, each in the right room unit.
  assert.deepEqual(setpoints, expected)
})

test('a unit number that no device has gets the exception of the gateway', () => {
  assert.equal(seen.nobody, 11)
})

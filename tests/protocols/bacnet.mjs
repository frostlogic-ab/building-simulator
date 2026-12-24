// Runs an unrelated BACnet client, bacpypes3, against the office template. Build the core first,
// with `cargo build -p bsim-core`.
//
//   node tests/protocols/bacnet.mjs
//
// It needs uv, which gets Python and bacpypes3 by itself: https://docs.astral.sh/uv/

import assert from 'node:assert/strict'
import { execFile, execFileSync, spawn } from 'node:child_process'
import { existsSync } from 'node:fs'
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
const office = join(root, 'templates/office')
const client = join(import.meta.dirname, 'bacnet_client.py')
const TIME = { timeout: 180_000 }

/** What the core says about each device that has BACnet on. */
let expected
/** What the client saw there, by the number of the device. */
let seen
let building

before(async () => {
  assert.ok(existsSync(core), 'Run `cargo build -p bsim-core` first.')
  const options = ['--protocol', 'bacnet-ip', '--format', 'json']
  const lists = execFileSync(core, ['addresses', office, ...options], { encoding: 'utf8' })
  expected = JSON.parse(lists)

  // Another building, or another BACnet program, may run on this computer.
  const ports = ['--modbus-port', '0', '--bacnet-port', '0', '--link-port', '0']
  building = spawn(core, ['serve', office, ...ports], { stdio: ['pipe', 'pipe', 'inherit'] })
  building.stdin.write('a-key-for-tests-with-40-characters-in-it\n')
  const port = await portOfRouter(building)
  const run = ['run', '--quiet', '--locked', '--script', client, port]
  const { stdout } = await promisify(execFile)('uv', run, { encoding: 'utf8', ...TIME })
  seen = JSON.parse(stdout)
}, TIME)

after(() => {
  // It ends by itself then.
  building?.stdin.end()
})

async function portOfRouter(program) {
  for await (const line of createInterface(program.stdout)) {
    const port = / bacnet-ip 127\.0\.0\.1:(\d+) device \d+$/.exec(line)?.[1]
    if (port) return port
  }
  assert.fail('The core ended before it said where the BACnet devices are.')
}

const seenOf = ({ device_number }) => seen[`device,${device_number}`]
const objectOf = ({ object_type, instance }) => `${object_type},${instance}`

test('the client finds every device that has BACnet on, and no other', () => {
  // The four room units.
  assert.equal(expected.length, 4)
  const numbers = expected.map((it) => `device,${it.device_number}`)
  assert.deepEqual(Object.keys(seen).sort(), numbers.sort())
  for (const list of expected) {
    assert.equal(seenOf(list).name, list.device)
    assert.equal(seenOf(list).description, list.name)
  }
})

test('it reads all points, as the address list says', () => {
  const units = { '°C': 'degrees-celsius', '%': 'percent', ppm: 'parts-per-million' }
  for (const list of expected) {
    const { points } = seenOf(list)
    assert.deepEqual(Object.keys(points).sort(), list.points.map(objectOf).sort())
    for (const point of list.points) {
      const read = points[objectOf(point)]
      const { 'present-value': value, ...rest } = read
      assert.deepEqual(rest, {
        'object-name': point.point,
        'status-flags': '',
        units: units[point.unit],
        'min-pres-value': point.min,
        'max-pres-value': point.max,
      })
      const text = `${list.device}/${point.point} is ${value}`
      assert.ok(value >= point.min && value <= point.max, text)
    }
    // A real one, and not a zero that nobody has set.
    const room = points['analog-input,1']['present-value']
    assert.ok(room > 10 && room < 30, `it is ${room} °C at ${list.device}`)
  }
})

test('it writes a setpoint, and only what it may', () => {
  for (const list of expected) {
    const { writes } = seenOf(list)
    assert.deepEqual(writes.inside, { refused: null, after: 22.3 })
    assert.match(writes.outside.refused, /value-out-of-range/)
    assert.equal(writes.outside.after, 22.3)
    assert.match(writes['to a sensor'].refused, /write-access-denied/)
    assert.notEqual(writes['to a sensor'].after, 20)
  }
})

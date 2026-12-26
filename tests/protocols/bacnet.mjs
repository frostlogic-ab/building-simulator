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
const KEY = 'a-key-for-tests-with-40-characters-in-it'

/** What the core says about each device that has BACnet on. */
let expected
/** What the client saw there, by the number of the device. */
let seen
let building

before(async () => {
  assert.ok(existsSync(core), 'Run `cargo build -p bsim-core` first.')
  const options = ['--protocol', 'bacnet-ip', '--format', 'json']
  const lists = execFileSync(core, ['addresses', office, ...options], {
    encoding: 'utf8',
  })
  expected = JSON.parse(lists)

  // Another building, or another BACnet program, may run on this computer.
  const ports = ['--modbus-port', '0', '--bacnet-port', '0', '--opcua-port', '0', '--link-port', '0']
  building = spawn(core, ['serve', office, ...ports], {
    stdio: ['pipe', 'pipe', 'inherit'],
  })
  building.stdin.write(`${KEY}\n`)
  const { api, port } = await portsOf(building)
  await runFor(3600, api)
  const run = ['run', '--quiet', '--locked', '--script', client, port]
  const { stdout } = await promisify(execFile)('uv', run, {
    encoding: 'utf8',
    ...TIME,
  })
  seen = JSON.parse(stdout)
}, TIME)

after(() => {
  // It ends by itself then.
  building?.stdin.end()
})

/** The port of the local API, which comes first, and that of the router. */
async function portsOf(program) {
  let api
  for await (const line of createInterface(program.stdout)) {
    api ??= line
    const port = / bacnet-ip 127\.0\.0\.1:(\d+) device \d+$/.exec(line)?.[1]
    if (port) return { api, port }
  }
  assert.fail('The core ended before it said where the BACnet devices are.')
}

/** Runs the building fast for so many simulated seconds, as the app would, and then in real time. */
async function runFor(seconds, api) {
  const socket = new WebSocket(`ws://127.0.0.1:${api}`, ['building-simulator', KEY])
  const setMode = (id, mode) =>
    socket.send(JSON.stringify({ id, command: { type: 'set-mode', mode } }))
  await new Promise((resolve, reject) => {
    socket.onopen = () => setMode(1, { type: 'fast', speed: 600 })
    socket.onerror = () => reject(new Error('The local API does not answer.'))
    socket.onclose = () => reject(new Error('The local API has closed the connection.'))
    socket.onmessage = ({ data }) => {
      const message = JSON.parse(data)
      if (message.type === 'state' && message.seconds >= seconds) resolve()
    }
  })
  setMode(2, { type: 'live' })
  socket.onclose = null
  socket.close()
}

const seenOf = ({ device_number }) => seen[`device,${device_number}`]
const objectOf = ({ object_type, instance }) => `${object_type},${instance}`

test('the client finds every device that has BACnet on, and no other', () => {
  // The five room units.
  assert.equal(expected.length, 5)
  const numbers = expected.map((it) => `device,${it.device_number}`)
  assert.deepEqual(Object.keys(seen).sort(), numbers.sort())
  for (const list of expected) {
    assert.equal(seenOf(list).name, list.device)
    assert.equal(seenOf(list).description, list.name)
  }
})

test('it reads all points, as the address list says', () => {
  const units = {
    '°C': 'degrees-celsius',
    '%': 'percent',
    ppm: 'parts-per-million',
  }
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

test('it reads a trend log by time range, in simulated time', () => {
  for (const list of expected) {
    const { name, records } = seenOf(list).log
    assert.equal(name, `${list.points[0].point}-log`)
    // It asked for the five after 00:19:30. The building came there within seconds.
    const times = [20, 21, 22, 23, 24].map((minute) => `2026-01-12T00:${minute}:00`)
    assert.deepEqual(
      records.map(([time]) => time),
      times,
    )
    for (const [, value] of records) {
      assert.ok(value > 10 && value < 30, `it was ${value} °C at ${list.device}`)
    }
  }
})

test('the stronger priority wins until it is released', () => {
  for (const list of expected) {
    const { writes } = seenOf(list)
    const outcomes = ['stronger', 'weaker', 'released'].map((it) => writes[it])
    assert.deepEqual(outcomes, [
      { refused: null, after: 18 },
      { refused: null, after: 18 },
      { refused: null, after: 25 },
    ])
  }
})

test('it gets a notice of a change that is large enough', () => {
  // It was 25 °C, and then 20, 20.5 and 22. The client can miss the first notice.
  for (const list of expected) assert.deepEqual(seenOf(list).notices.slice(-2), [20, 22])
  for (const list of expected) assert.ok(seenOf(list).notices.length <= 3, 'there are too many')
})

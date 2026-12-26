// Runs an unrelated OPC UA client, asyncua, against the office template, in which every device
// speaks OPC UA. Build the core first, with `cargo build -p bsim-core`.
//
//   node tests/protocols/opcua.mjs
//
// It needs uv, which gets Python and asyncua by itself: https://docs.astral.sh/uv/

import assert from 'node:assert/strict'
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { after, before, test } from 'node:test'

import { addressesOf, connect, office, runFor, see, serve, TIME } from './building.mjs'

/** Which one the client writes to, and what. */
const OPERATED = { device: 'room-unit-1', setpoint: 'setpoint', sensor: 'room-temperature' }

const folder = mkdtempSync(join(tmpdir(), 'bsim-opcua-'))
/** What the core says about each device. */
let expected
/** What the client saw there. */
let seen
let login
/** What the activity list says after that. */
let activity
let building

before(async () => {
  const copy = officeOnOpcUa()
  expected = addressesOf(copy, 'opc-ua')
  building = await serve(copy)
  const ports = await portsOf(building)
  await runFor(3600, building.api)
  const answer = await see(
    'opcua_client.py',
    JSON.stringify({
      ports,
      start: '2026-01-12T00:20:00+01:00',
      operate: {
        ...OPERATED,
        port: ports[OPERATED.device],
        user: join(building.user, 'opcua/user.json'),
        folder,
      },
    }),
  )
  seen = answer.devices
  login = answer.login
  const app = await connect(building.api)
  // The first state has the whole list.
  activity = (await app.until(() => true)).activity
  app.close()
}, TIME)

after(async () => {
  await building?.end()
  rmSync(folder, { recursive: true, force: true })
})

/** The office, with every device that is on the network on OPC UA and on nothing else. */
function officeOnOpcUa() {
  const copy = join(folder, 'office')
  cpSync(office, copy, { recursive: true })
  const file = join(copy, 'equipment.json')
  const content = JSON.parse(readFileSync(file, 'utf8'))
  const devices = new Set(addressesOf(office).map((it) => it.device))
  for (const it of content.equipment) if (devices.has(it.id)) it.protocols = ['opc-ua']
  writeFileSync(file, JSON.stringify(content))
  return copy
}

/** The port of each device. */
async function portsOf({ lines }) {
  const ports = {}
  for await (const line of lines) {
    const [, device, port] = /^(\S+) opc-ua 127\.0\.0\.1:(\d+)$/.exec(line) ?? []
    if (port) ports[device] = Number(port)
    if (Object.keys(ports).length === expected.length) return ports
  }
  assert.fail('The core ended before it said where the devices are.')
}

test('every device has a server with one object, and its points as the address list says', () => {
  assert.ok(expected.length >= 10, `there are only ${expected.length}`)
  for (const list of expected) {
    const { uri, name, points } = seen[list.device]
    assert.equal(uri, `urn:building-simulator:device:${list.device}`)
    assert.equal(name, list.device)
    const found = points.map(({ node_id, name, type, min, max, unit, writable }) => {
      return { node_id, point: name, data_type: type, min, max, unit, writable }
    })
    const listed = list.points.map((it) => ({
      node_id: it.node_id,
      point: it.point,
      data_type: it.data_type,
      // Only a number has a range there.
      min: it.kind === 'number' ? it.min : null,
      max: it.kind === 'number' ? it.max : null,
      unit: it.unit ?? null,
      writable: it.access !== 'read',
    }))
    // OPC UA promises no order.
    const inOrder = (them) => them.sort((a, b) => (a.point < b.point ? -1 : 1))
    assert.deepEqual(inOrder(found), inOrder(listed))
  }
})

test('every value is good and inside its range', () => {
  for (const [device, { points }] of Object.entries(seen)) {
    for (const { name, value, status, min, max } of points) {
      const text = `${device}/${name} is ${value} (${status})`
      assert.match(status, /^Good/, text)
      if (min !== null) assert.ok(value >= min && value <= max, text)
    }
  }
})

test('it writes a setpoint, and only what it may', () => {
  const { writes } = seen[OPERATED.device]
  const { inside, outside } = writes
  assert.deepEqual(inside, { refused: null, after: 22.3 })
  assert.deepEqual(outside, { refused: 'BadOutOfRange', after: 22.3 })
  assert.deepEqual(writes['as text'], { refused: 'BadTypeMismatch', after: 22.3 })
  assert.equal(writes['to a sensor'].refused, 'BadNotWritable')
  assert.notEqual(writes['to a sensor'].after, 20)
})

test('it is told of each new value that it has subscribed to', () => {
  assert.deepEqual(seen[OPERATED.device].told, [22.3, 20, 23])
})

test('it reads the history by time, in simulated time', () => {
  // In UTC. The building is one hour ahead.
  const times = [20, 21, 22, 23, 24].map((minute) => `2026-01-11T23:${minute}:00`)
  for (const [device, { history }] of Object.entries(seen)) {
    const found = history.map(([time]) => time.replace('+00:00', ''))
    assert.deepEqual(found, times, device)
  }
})

test('a user signs in over an encrypted connection, only with the right password', () => {
  assert.deepEqual(login.right.written, { refused: null, after: 21.5 })
  assert.match(login.wrong.refused, /^Bad(UserAccessDenied|IdentityTokenRejected)$/)
})

test('the activity list says who has written', () => {
  const writes = activity.filter((it) => it.point === `${OPERATED.device}/${OPERATED.setpoint}`)
  const { address } = seen[OPERATED.device]
  assert.deepEqual(
    writes.map(({ who, new: value }) => [who, value]),
    [
      [address, 22.3],
      [address, 20],
      [address, 23],
      [`${login.right.user} (${login.right.address})`, 21.5],
    ],
  )
})

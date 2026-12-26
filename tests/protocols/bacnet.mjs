// Runs an unrelated BACnet client, bacpypes3, against the office template. Build the core first,
// with `cargo build -p bsim-core`.
//
//   node tests/protocols/bacnet.mjs
//
// It needs uv, which gets Python and bacpypes3 by itself: https://docs.astral.sh/uv/

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { after, before, test } from 'node:test'

import { addressesOf, office, runFor, see, serve, TIME } from './building.mjs'

/** What the core says about each device that has BACnet on. */
let expected
/** What the client saw there, by the number of the device. */
let seen
let building

before(async () => {
  expected = addressesOf(office, 'bacnet-ip')
  building = await serve(office)
  const port = await portOfRouter(building)
  await runFor(3600, building.api)
  seen = await see('bacnet_client.py', port)
}, TIME)

after(() => building?.end())

async function portOfRouter({ lines }) {
  for await (const line of lines) {
    const port = / bacnet-ip 127\.0\.0\.1:(\d+) device \d+$/.exec(line)?.[1]
    if (port) return port
  }
  assert.fail('The core ended before it said where the BACnet devices are.')
}

const seenOf = ({ device_number }) => seen[`device,${device_number}`]
const objectOf = ({ object_type, instance }) => `${object_type},${instance}`

test('the client finds every device that has BACnet on, and no other', () => {
  const { equipment } = JSON.parse(readFileSync(join(office, 'equipment.json'), 'utf8'))
  const units = equipment.filter(({ type }) => type === 'room-unit').map(({ id }) => id)
  assert.ok(units.length > 0)
  assert.deepEqual(expected.map((it) => it.device).sort(), units.sort())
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

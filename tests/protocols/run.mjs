// Lets the BMS read and write the office over Modbus TCP, BACnet/IP and OPC UA, with the same
// scenario for each. Every device of `templates/office` speaks all three in a copy. Build both
// programs first, with `cargo build -p bsim-core -p bsim-bms`.
//
//   node tests/protocols/run.mjs
//
// Three BMSes look at the same building, one over each protocol. While it stands still, they must all
// read what is true, within the rounding of their protocol. Then each writes to every point that it
// can, and all three must read that.

import assert from 'node:assert/strict'
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { after, before, test } from 'node:test'

import { addressesOf, connect, office, runFor, serve, startBms, TIME } from './building.mjs'

const PROTOCOLS = ['modbus-tcp', 'bacnet-ip', 'opc-ua']

/** How long the BMS may take to read a new value, in milliseconds. It asks every second. */
const PATIENCE = 20_000

/** What 32 bits leave of a number, for each of its size. */
const SINGLE = 2 ** -23

const readJson = (file) => JSON.parse(readFileSync(file, 'utf8'))
const folder = mkdtempSync(join(tmpdir(), 'bsim-protocols-'))
/** The type of each device. */
const types = new Map()
/** The address list of each device, by the protocol. */
const lists = new Map()
/** The BMS for each protocol. */
const stations = new Map()
let building
let core

before(async () => {
  const copy = officeOnAll()
  for (const it of PROTOCOLS) lists.set(it, addressesOf(copy, it))
  building = await serve(copy)
  const ports = await portsOf(building)
  await runFor(3600, building.api)
  core = await stateOf(building.api, 'building-simulator')
  await standStill()
  // The devices show a switch that is on, which an alarm can be about.
  const isOn = lists
    .get('opc-ua')
    .flatMap(pointsOf)
    .find(({ id }) => truth(id) === true)
  for (const protocol of PROTOCOLS) {
    const project = projectFor(protocol, ports, isOn.id)
    const bms = await startBms(project, building)
    const state = await stateOf(bms.api, 'building-simulator-bms')
    stations.set(protocol, { ...state, end: () => (state.close(), bms.end()) })
  }
}, TIME)

after(async () => {
  for (const it of stations.values()) await it.end()
  core?.close()
  await building?.end()
  rmSync(folder, { recursive: true, force: true })
})

/** The office, with every device on every protocol. */
function officeOnAll() {
  const copy = join(folder, 'office')
  cpSync(office, copy, { recursive: true })
  const file = join(copy, 'equipment.json')
  const content = readJson(file)
  const devices = new Set(addressesOf(office).map((it) => it.device))
  for (const it of content.equipment) {
    if (!devices.has(it.id)) continue
    it.protocols = PROTOCOLS
    types.set(it.id, it.type)
  }
  writeFileSync(file, JSON.stringify(content))
  return copy
}

/** The port of each device over each protocol, for example that of `ahu-1 opc-ua`. */
async function portsOf({ lines }) {
  const ports = new Map()
  for await (const line of lines) {
    const [, device, port] = /^(\S+ \S+) 127\.0\.0\.1:(\d+)/.exec(line) ?? []
    if (port) ports.set(device, Number(port))
    if (ports.size === types.size * PROTOCOLS.length) return ports
  }
  assert.fail('The core ended before it said where the devices are.')
}

/** A connection that puts together all that it is told. */
async function stateOf(api, name) {
  const connection = await connect(api, name)
  const points = new Map()
  const devices = new Map()
  const add = (state) => {
    for (const [id, values] of Object.entries(state.points)) points.set(id, values)
    for (const [id, values] of Object.entries(state.devices ?? {})) devices.set(id, values)
  }
  const wait = async (isEnough) => {
    let last
    await connection.until((state) => {
      add(state)
      last = state
      return isEnough(state)
    })
    return last
  }
  await wait(() => true)
  return { ...connection, points, devices, wait }
}

async function standStill() {
  core.setMode({ type: 'paused' })
  await core.wait(({ mode }) => mode.type === 'paused')
}

/** The BMS has nothing to decide, and only does what this test asks for. */
function projectFor(protocol, ports, isOn) {
  const project = join(folder, protocol)
  mkdirSync(join(project, 'devices'), { recursive: true })
  const write = (file, content) => writeFileSync(join(project, file), JSON.stringify(content))
  const own = lists.get(protocol).map((it) => {
    return { ...it, port: ports.get(`${it.device} ${protocol}`) }
  })
  const router = `127.0.0.1:${own[0].port}`
  write('project.json', {
    format_version: 1,
    name: protocol,
    poll: { interval_s: 1, timeout_s: 0.9, tries: 3 },
    ...(protocol === 'bacnet-ip' && { bacnet: { router } }),
  })
  for (const it of own) write(`devices/${it.device}.json`, it)
  // The BMS switches something on when a person acknowledges an alarm.
  const switches = own
    .flatMap(pointsOf)
    .filter(({ kind, canWrite }) => canWrite && kind === 'switch')
  const devices = switches.map(({ id }) => {
    const alarm = { id: alarmOf(id), text: `Turn on ${id}`, priority: 'low' }
    return { ...alarm, point: isOn, acknowledge: id }
  })
  write('alarms.json', { format_version: 1, devices })
  return project
}

const alarmOf = (point) => point.replace('/', '-')

const pointsOf = ({ device, points }) =>
  points.map(({ point, access, ...it }) => ({
    ...it,
    device,
    id: `${device}/${point}`,
    canWrite: access !== 'read',
  }))

/** What a perfect protocol would tell. What can be written gives back what is asked for. */
function truth(id) {
  const { measured, commanded } = core.points.get(id) ?? {}
  return measured ?? commanded
}

/** How far a number may be from the truth, only because of how the protocol writes it. */
function rounding(protocol, value, { scale }) {
  const tiny = 1e-9
  switch (protocol) {
    case 'modbus-tcp':
      return scale / 2 + tiny
    case 'bacnet-ip':
      return Math.abs(value) * SINGLE + tiny
    // It has all 64 bits.
    case 'opc-ua':
      return 0
  }
}

/** Each protocol with each of its points, and what the BMS has read there. */
function* readings() {
  for (const [protocol, { points }] of stations) {
    for (const point of lists.get(protocol).flatMap(pointsOf)) {
      yield { protocol, point, read: points.get(point.id)?.value }
    }
  }
}

/** Those that are further from the truth than their protocol makes them, in words. */
function wrong(allowed = rounding) {
  const found = []
  for (const { protocol, point, read } of readings()) {
    const value = truth(point.id)
    const isRight =
      typeof value === 'number'
        ? Math.abs(read - value) <= allowed(protocol, value, point)
        : read === value
    if (!isRight) found.push(`${point.id} over ${protocol} is ${read}, and not ${value}`)
  }
  return found
}

/** Waits until every BMS has read what is true. */
async function untilRight(allowed) {
  const end = performance.now() + PATIENCE
  while (wrong(allowed).length > 0 && performance.now() < end) {
    await Promise.all([...stations.values()].map((it) => it.wait(() => true)))
  }
  assert.deepEqual(wrong(allowed), [])
}

test('every type of device is on all three protocols, with the same points', () => {
  const known = new Set(types.values())
  assert.ok(known.size >= 10, `there are only ${known.size}`)
  const [first, ...others] = PROTOCOLS.map((protocol) => {
    const points = lists.get(protocol).flatMap(pointsOf)
    const same = points.map(({ id, kind, canWrite }) => ({ id, kind, canWrite }))
    // Each protocol has an order of its own.
    return same.sort((a, b) => (a.id < b.id ? -1 : 1))
  })
  assert.deepEqual(new Set(first.map(({ id }) => types.get(id.split('/')[0]))), known)
  for (const it of others) assert.deepEqual(it, first)
})

test('all three read the same values, within the rounding of each', async () => {
  await untilRight()
  for (const [protocol, { devices }] of stations) {
    const contacts = [...devices].map(([device, { contact }]) => [device, contact])
    const online = [...types.keys()].map((device) => [device, 'online'])
    assert.deepEqual(contacts.sort(), online.sort(), protocol)
  }
})

for (const [index, protocol] of PROTOCOLS.entries()) {
  test(`all three read what the BMS writes over ${protocol}`, async () => {
    const station = stations.get(protocol)
    const points = lists
      .get(protocol)
      .flatMap(pointsOf)
      .filter((it) => it.canWrite)
    // The devices without any only measure.
    const written = new Set(points.map((it) => types.get(it.device)))
    assert.ok(written.size >= 8, `it writes to only ${written.size} types`)

    const wanted = new Map()
    for (const { id, kind, min, max } of points) {
      if (kind === 'switch') {
        core.send({ type: 'write', point: id, value: false })
        wanted.set(id, true)
      } else {
        // Another one for each protocol, in the middle half of what the point can be.
        const value = Math.round(min + (max - min) * (0.25 + 0.2 * index))
        wanted.set(id, value === truth(id) ? value + 1 : value)
      }
    }
    await untilRight()
    for (const { id, kind } of points) {
      if (kind === 'switch') station.send({ type: 'acknowledge', alarm: alarmOf(id) })
      else station.send({ type: 'set-setpoint', point: id, value: wanted.get(id) })
    }
    const isDone = () => [...wanted].every(([id, value]) => core.points.get(id).commanded === value)
    const end = performance.now() + PATIENCE
    while (!isDone() && performance.now() < end) await core.wait(() => true)
    const commanded = new Map([...wanted.keys()].map((id) => [id, core.points.get(id).commanded]))
    assert.deepEqual(commanded, wanted)
    await untilRight()
  })
}

test('all three hear what changes while the building runs', async () => {
  const before = new Map(core.points)
  core.setMode({ type: 'fast', speed: 60 })
  const { seconds } = await core.wait(({ mode }) => mode.type === 'fast')
  await core.wait((state) => state.seconds >= seconds + 600)
  await standStill()
  const changed = [...core.points].filter(([id, now]) => now.measured !== before.get(id)?.measured)
  assert.ok(changed.length > 20, `only ${changed.length} points have changed`)
  // A device tells of a change over BACnet and OPC UA when it is large enough to matter.
  const steps = new Map()
  for (const it of lists.get('modbus-tcp').flatMap(pointsOf)) steps.set(it.id, it.scale)
  await untilRight((_protocol, _value, { id }) => steps.get(id) + 1e-9)
})

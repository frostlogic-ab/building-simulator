import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join, relative } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { BmsProcess, BmsProject } from '../../src/main/bms-process'
import { DevicesOnNetwork, LocalProgram } from '../../src/main/core-process'
import { placeInWords, visibleLine, waterRange } from '../../src/renderer/ui/bms/curve'
import { BmsFeed } from '../../src/renderer/ui/bms/feed'
import { requestInWords } from '../../src/renderer/ui/bms/requests'
import { foundInWords } from '../../src/renderer/ui/bms/found'
import {
  leadInWords,
  limitsOf,
  toTime,
  usualHours,
  withDayChanged,
  withEnd,
  withLead,
  withStart,
} from '../../src/renderer/ui/bms/week'
import {
  certificateInWords,
  contactMark,
  formatMoment,
  formatValue,
  headline,
  nameOf,
  overviewRows,
  pointName,
} from '../../src/renderer/ui/bms/words'
import type {
  AddressList,
  Alarm,
  AlarmState,
  ClientMessage,
  Control,
  Device,
  HeatingCurve,
  Message,
  NodeValue,
  ObjectType,
  ObjectValue,
  OpcUaService,
  Point,
  Project,
  Request,
  Schedule,
  ServerMessage,
  Service,
  State,
} from '../../src/shared/bms-api'

const celsius = { unit: '°C', min: 5, max: 35, step: 0.1 }
const number = (id: string, address: number, writable = false): Point => ({
  ...point(id, address, writable),
  range: celsius,
})
const point = (id: string, address: number, writable = false): Point => ({
  id,
  writable,
  place: { type: 'register', table: writable ? 'holding' : 'input', address },
})

const project: Project = {
  name: 'One room',
  time_zone: 'utc',
  poll_interval_s: 5,
  devices: [
    {
      id: 'ahu-1',
      name: 'Air handling unit',
      protocol: 'modbus-tcp',
      address: '127.0.0.1:5021',
      points: [
        number('ahu-1/outdoor-air', 0),
        number('ahu-1/supply-air', 1),
        point('ahu-1/running', 2),
        point('ahu-1/auto', 0, true),
        number('ahu-1/supply-air-setpoint', 1, true),
      ],
    },
    {
      id: 'room-unit-1',
      name: 'Room unit',
      protocol: 'modbus-tcp',
      address: '127.0.0.1:5022',
      points: [number('room-unit-1/room-temperature', 0), number('room-unit-1/setpoint', 0, true)],
    },
  ],
}

const week: Schedule = {
  monday: { unit_start: '03:00', start: '07:00', end: '19:00' },
  tuesday: { unit_start: '04:00', start: '07:00', end: '19:00' },
  wednesday: { unit_start: '04:00', start: '07:00', end: '19:00' },
}

const alarm = (id: string, state: AlarmState): Alarm => ({
  id,
  text: 'The room is too cold',
  priority: 'low',
  device: 'room-unit-1',
  state,
  since_ms: 0,
})

const START = Date.UTC(2026, 0, 12, 8, 41)

const state = (changes: Partial<State> = {}): ServerMessage => ({
  type: 'state',
  time_ms: START,
  devices: {},
  points: {},
  requests: [],
  ...changes,
})

const first = state({
  devices: { 'ahu-1': { contact: 'online' }, 'room-unit-1': { contact: 'online' } },
  points: {
    'ahu-1/supply-air': { contact: 'online', value: 24.12 },
    'ahu-1/outdoor-air': { contact: 'online', value: -10 },
    'ahu-1/running': { contact: 'online', value: true },
    'ahu-1/auto': { contact: 'online', value: true, asked_for: true },
    'ahu-1/supply-air-setpoint': { contact: 'online', value: 24, asked_for: 24 },
    'room-unit-1/room-temperature': { contact: 'online', value: 20.9 },
    'room-unit-1/setpoint': { contact: 'online', value: 21 },
  },
  alarms: [],
})

/** A feed of a BMS that runs, with all that it has sent. */
function runningFeed(...messages: ServerMessage[]) {
  const feed = new BmsFeed()
  const sent: ClientMessage[] = []
  feed.starting()
  feed.connected((message) => sent.push(message))
  for (const message of [{ type: 'project' as const, ...project }, first, ...messages]) {
    feed.receive(message)
  }
  return { feed, sent }
}

function knownBy(feed: BmsFeed) {
  if (!feed.known) throw new Error('The BMS knows nothing')
  return feed.known
}

describe('the feed', () => {
  it('keeps where the requests of the BMS came from, also after a restart', () => {
    const from = (address?: string) =>
      state({
        requests: [
          {
            number: 1,
            time_ms: START,
            device: 'ahu-1',
            ...(address && { from: address }),
            message: {
              protocol: 'modbus-tcp',
              action: 'read',
              table: 'input',
              address: 0,
              count: 1,
            },
            answered: true,
          },
        ],
      })
    const { feed } = runningFeed(from('127.0.0.1:50354'), from('127.0.0.1:50354'), from())
    feed.starting()
    for (const message of [{ type: 'project' as const, ...project }, from('127.0.0.1:50360')]) {
      feed.receive(message)
    }
    expect([...feed.addresses]).toEqual(['127.0.0.1:50354', '127.0.0.1:50360'])
  })

  it('starts with nothing, and keeps what does not change', () => {
    expect(new BmsFeed()).toMatchObject({ status: 'starting', known: undefined, openAlarms: 0 })
    const { feed } = runningFeed(
      state({ points: { 'ahu-1/supply-air': { contact: 'online', value: 25 } } }),
    )
    const { points, devices } = knownBy(feed)
    expect(feed.status).toBe('running')
    expect(points['ahu-1/supply-air']?.value).toBe(25)
    expect(points['room-unit-1/setpoint']?.value).toBe(21)
    expect(devices['ahu-1']?.contact).toBe('online')
  })

  it('counts the alarms that nobody has acknowledged', () => {
    const alarms = [alarm('a', 'active'), alarm('b', 'back-to-normal'), alarm('c', 'acknowledged')]
    const { feed } = runningFeed(state({ alarms }))
    expect(feed.openAlarms).toBe(2)
    feed.receive(state())
    expect(feed.openAlarms).toBe(2)
    feed.receive(state({ alarms: [] }))
    expect(feed.openAlarms).toBe(0)
  })

  it('keeps the last values when the BMS stops, and forgets them when another one speaks', () => {
    const { feed } = runningFeed()
    feed.ended('stopped')
    expect(feed.status).toBe('stopped')
    expect(knownBy(feed).points['room-unit-1/setpoint']?.value).toBe(21)

    feed.starting()
    feed.receive({ type: 'project', ...project })
    expect(knownBy(feed).points['room-unit-1/setpoint']?.value).toBe(21)
    feed.receive(state({ time_ms: null }))
    expect(knownBy(feed)).toMatchObject({ time: null, points: {}, alarms: [] })
  })

  it('knows a BMS that has been replaced by a newer one', () => {
    const feed = new BmsFeed()
    const isNewest = feed.starting()
    expect(isNewest()).toBe(true)
    feed.starting()
    expect(isNewest()).toBe(false)
  })

  it('tells each sender what came of its command', async () => {
    const { feed, sent } = runningFeed()
    const setpoint = feed.send({ type: 'set-setpoint', point: 'room-unit-1/setpoint', value: 40 })
    const trend = feed.send({ type: 'get-trend', point: 'room-unit-1/setpoint' })
    const [one, two] = sent.map(({ id }) => id)
    feed.receive({ type: 'trend', id: two ?? 0, times_ms: [1], values: [21] })
    feed.receive({ type: 'refused', id: one ?? 0, reason: 'too warm' })
    expect(await setpoint).toEqual({ accepted: false, reason: 'too warm' })
    expect(await trend).toMatchObject({ accepted: true, stored: { times_ms: [1], values: [21] } })
  })

  it('answers a command also when another BMS starts before the old one has', async () => {
    const { feed } = runningFeed()
    const waiting = feed.send({ type: 'acknowledge', alarm: 'a' })
    feed.starting()
    expect(await waiting).toMatchObject({ accepted: false })
  })

  it('keeps the trends that it has read when the BMS stops, until another one speaks', async () => {
    const stored = ['room-unit-1/setpoint', 'ahu-1/supply-air']
    const { feed, sent } = runningFeed(
      {
        type: 'project',
        ...project,
        trends: { points: stored, interval_s: 60, keep_days: 30 },
      },
      state(),
    )
    const loaded = feed.loadAllTrends()
    expect(sent.map(({ command }) => command)).toEqual(
      stored.map((point) => ({ type: 'get-trend', point, from_ms: START - 24 * 3600 * 1000 })),
    )
    for (const { id } of sent) {
      feed.receive({ type: 'trend', id, times_ms: [START], values: [id] })
    }
    await loaded
    feed.ended('stopped')
    expect(stored.map((point) => feed.trend(point)?.values)).toEqual([[1], [2]])

    // What cannot be read any more takes nothing away.
    await feed.loadTrend('ahu-1/supply-air')
    expect(feed.trend('ahu-1/supply-air')?.values).toEqual([2])
    expect(feed.trend('ahu-1/outdoor-air')).toBeUndefined()

    feed.starting()
    feed.receive({ type: 'project', ...project })
    feed.receive(state())
    expect(feed.trend('ahu-1/supply-air')).toBeUndefined()
  })

  it('refuses commands when the BMS is gone', async () => {
    const { feed } = runningFeed()
    const refused = { accepted: false, reason: 'the BMS is not running' }
    const waiting = feed.send({ type: 'acknowledge', alarm: 'a' })
    feed.ended('stopped')
    expect(await waiting).toEqual(refused)
    expect(await feed.send({ type: 'acknowledge', alarm: 'a' })).toEqual(refused)
  })
})

describe('the overview and the devices', () => {
  const rowsOf = (feed: BmsFeed) =>
    new Map(overviewRows(knownBy(feed), feed.status).map((row) => [row.name, row]))

  it('shows what the BMS reads, and what it asks for', () => {
    const rows = rowsOf(runningFeed().feed)
    const online = { colour: 'good', text: 'Online' }
    expect([...rows.keys()]).toEqual([
      'AHU-1 supply air',
      'AHU-1 outdoor air',
      'AHU-1 running',
      'Room unit 1 room temperature',
    ])
    expect(rows.get('AHU-1 supply air')).toMatchObject({
      reads: '24.1 °C',
      asksFor: '24.0 °C',
      note: '',
      mark: online,
    })
    expect(rows.get('AHU-1 outdoor air')).toMatchObject({ reads: '−10.0 °C', asksFor: '' })
    // Nobody has changed it, so the BMS has no wish of its own.
    expect(rows.get('Room unit 1 room temperature')).toMatchObject({ asksFor: '21.0 °C', note: '' })
  })

  it('says when a device has something else than the BMS wants', () => {
    const point = 'ahu-1/supply-air-setpoint'
    const { feed } = runningFeed(
      state({ points: { [point]: { contact: 'online', value: 30, asked_for: 24 } } }),
    )
    const row = () => rowsOf(feed).get('AHU-1 supply air')
    expect(row()).toMatchObject({ asksFor: '24.0 °C', note: 'The device has 30.0 °C' })
    const refusal = 'illegal data value'
    feed.receive(
      state({ points: { [point]: { contact: 'online', value: 30, asked_for: 24, refusal } } }),
    )
    expect(row()?.note).toBe('Refused: illegal data value')
  })

  it('marks old values, and devices that do not answer', () => {
    const { feed } = runningFeed(
      state({ points: { 'ahu-1/supply-air': { contact: 'silent', value: 24 } } }),
    )
    const texts = () => [...rowsOf(feed).values()].map(({ mark }) => mark.text)
    expect(texts()).toEqual(['No contact', 'Online', 'Online', 'Online'])
    feed.ended('stopped')
    expect(texts()).toEqual(['No contact', 'Last known', 'Last known', 'Last known'])
    expect(contactMark('online', 'stopped', 'devices').text).toBe('Not asked')
    expect(contactMark('silent', 'running', 'devices').text).toBe('Silent')
    expect(contactMark('never-read', 'running', 'devices').text).toBe('Not read yet')
  })

  it('has one main value for each device', () => {
    const known = knownBy(runningFeed().feed)
    expect(headline(known, 'ahu-1')).toBe('24.1 °C')
    expect(headline(known, 'room-unit-1')).toBe('20.9 °C')
  })

  it('writes names, values and times for people', () => {
    expect([nameOf('ahu-1'), nameOf('room-unit-1')]).toEqual(['AHU-1', 'Room unit 1'])
    expect(nameOf('hot-water-station-1')).toBe('Hot water station 1')
    expect(pointName('ahu-1/coil-return-water')).toBe('AHU-1 coil return water')
    expect(formatValue(undefined, celsius)).toBe('–')
    expect(formatValue(true)).toBe('On')
    expect(formatValue(149.6, { unit: 'l/s', min: 0, max: 10_000, step: 1 })).toBe('150 l/s')
    expect(formatMoment(START, 'utc')).toBe('Mon 12 Jan, 08:41')
  })
})

describe('the heating curve and the rooms', () => {
  const curve: HeatingCurve = {
    outdoor_temperature: 'weather-station-1/outdoor-temperature',
    supply_setpoint: 'substation-1/supply-setpoint',
    shift_k: 0,
    line: [
      { outdoor_c: -30, supply_c: 60 },
      { outdoor_c: 0, supply_c: 45 },
      { outdoor_c: 15, supply_c: 30 },
    ],
    now: { outdoor_c: -6.2, supply_c: 48.1 },
  }
  const control: Control = {
    schedule: week,
    period: 'closed',
    unit_on: 'ahu-1/auto',
    unit_running: 'ahu-1/running',
    supply_air_setpoint: 'ahu-1/supply-air-setpoint',
    heating_curve: curve,
    rooms: {
      mode: 'night',
      shift_k: 0,
      night_setback_k: 2,
      warm_up_h: 3,
      rooms: [
        {
          name: 'Library',
          temperature: 'room-unit-1/room-temperature',
          setpoint: 'room-unit-1/setpoint',
          occupied: true,
        },
      ],
    },
  }

  it('draws the curve from the mildest to the coldest weather, also beyond its corners', () => {
    expect(visibleLine(curve)).toEqual([
      { outdoor_c: 20, supply_c: 30 },
      { outdoor_c: 15, supply_c: 30 },
      { outdoor_c: 0, supply_c: 45 },
      { outdoor_c: -20, supply_c: 55 },
    ])
    const [point] = curve.line
    if (!point) throw new Error('There is a point')
    expect(visibleLine({ ...curve, line: [point] }).map((it) => it.supply_c)).toEqual([60, 60])
  })

  it('makes room for water that is hotter than usual', () => {
    expect(waterRange(curve)).toEqual({ from: 20, to: 70 })
    const hot = { ...curve, line: [{ outdoor_c: -20, supply_c: 80 }] }
    expect(waterRange(hot)).toEqual({ from: 20, to: 80 })
  })

  it('says where on the curve the BMS is', () => {
    expect(placeInWords(curve)).toBe('48 °C water at −6 °C')
    const { now, ...unknown } = curve
    expect(placeInWords(unknown)).toBe('')
  })

  it('leaves the rooms with a tile out of the main values', () => {
    const { feed } = runningFeed(state({ control }))
    const names = overviewRows(knownBy(feed), feed.status).map(({ name }) => name)
    expect(names).toEqual(['AHU-1 supply air', 'AHU-1 outdoor air', 'AHU-1 running'])
  })

  it('says that the radiators warm the rooms, and the unit only ventilates', () => {
    const hours = { unit_start: '07:00', start: '07:00', end: '19:00' }
    const heating =
      'At night the rooms may cool by the amount you set. ' +
      'The radiators start to warm them 3 h before people come.'
    expect(leadInWords({ monday: hours }, control.rooms)).toBe(
      `Ventilation runs in working hours. ${heating}`,
    )
    expect(leadInWords(week, control.rooms)).toBe(
      `Ventilation starts 3 h before people come, and 4 h before on Monday. ${heating}`,
    )
  })
})

describe('the traffic', () => {
  const request = (changes: Partial<Request> = {}): Request => ({
    number: 1,
    time_ms: START + 5000,
    device: 'ahu-1',
    message: overModbus(),
    answered: true,
    ...changes,
  })
  const overModbus = (changes: object = {}): Message => ({
    protocol: 'modbus-tcp',
    action: 'read',
    table: 'input',
    address: 0,
    count: 1,
    registers: [65403],
    ...changes,
  })
  const inWords = (changes: object) => {
    const said = request({ message: overModbus(changes) })
    const { request: asked, answer } = requestInWords(said, project)
    return `${asked} ${answer}`
  }

  it('says what goes over BACnet as people who know it do', () => {
    const [, room] = project.devices
    if (!room) throw new Error('There is no room unit')
    const object = (id: string, object_type: ObjectType, instance: number): Point => ({
      ...number(id, 0),
      place: { type: 'object', object_type, instance },
    })
    const points = [
      object('room-unit-1/room-temperature', 'analog-input', 1),
      object('room-unit-1/setpoint', 'analog-value', 1),
    ]
    const device: Device = { ...room, protocol: 'bacnet-ip', device_number: 1004, points }
    const say = (service: Service, objects: ObjectValue[], priority?: number) => {
      const message: Message = {
        protocol: 'bacnet-ip',
        service,
        objects,
        ...(priority && { priority }),
      }
      const said = request({ device: 'room-unit-1', message })
      const words = requestInWords(said, { ...project, devices: [device] })
      return `${words.request} ${words.answer}`
    }
    const temperature: ObjectValue = { object_type: 'analog-input', instance: 1, value: 21.3 }
    const setpoint: ObjectValue = { object_type: 'analog-value', instance: 1 }

    expect(say('who-is', [])).toBe('Who-Is 1004 → I-Am')
    expect(say('read-property', [temperature])).toBe('ReadProperty AI:1 present-value → 21.3 °C')
    expect(say('read-property-multiple', [temperature, { ...setpoint, value: 22 }])).toBe(
      'ReadPropertyMultiple present-value of 2 objects → 21.3 °C, 22.0 °C',
    )
    expect(say('subscribe-cov-property', [setpoint])).toBe(
      'SubscribeCOVProperty AV:1 present-value → accepted',
    )
    expect(say('cov-notification', [temperature])).toBe(
      'COVNotification AI:1 present-value → 21.3 °C',
    )
    expect(say('write-property', [{ ...setpoint, value: 22.5 }], 16)).toBe(
      'WriteProperty AV:1 present-value = 22.5 °C at priority 16 → accepted',
    )
    // Without a value, it lets go.
    expect(say('write-property', [setpoint], 16)).toBe(
      'WriteProperty AV:1 present-value = NULL at priority 16 → accepted',
    )
  })

  it('says what goes over OPC UA as people who know it do', () => {
    const [, room] = project.devices
    if (!room) throw new Error('There is no room unit')
    const node = (id: string): Point => ({
      ...number(`room-unit-1/${id}`, 0),
      place: { type: 'node', node_id: `ns=2;s=${id}`, data_type: 'Double' },
    })
    const points = [node('room-temperature'), node('setpoint')]
    const device: Device = { ...room, protocol: 'opc-ua', points }
    const say = (service: OpcUaService, nodes: NodeValue[]) => {
      const message: Message = { protocol: 'opc-ua', service, nodes }
      const said = request({ device: 'room-unit-1', message })
      const words = requestInWords(said, { ...project, devices: [device] })
      return `${words.request} ${words.answer}`
    }
    const temperature: NodeValue = { node_id: 'ns=2;s=room-temperature', value: 21.3 }
    const setpoint: NodeValue = { node_id: 'ns=2;s=setpoint' }

    expect(say('create-session', [])).toBe('CreateSession → accepted')
    expect(say('create-monitored-items', [temperature, setpoint])).toBe(
      'CreateMonitoredItems 2 nodes → accepted',
    )
    expect(say('publish', [temperature])).toBe('Publish ns=2;s=room-temperature → 21.3 °C')
    expect(say('read', [temperature, { ...setpoint, value: 22 }])).toBe(
      'Read 2 nodes → 21.3 °C, 22.0 °C',
    )
    expect(say('write', [{ ...setpoint, value: 22.5 }])).toBe(
      'Write ns=2;s=setpoint = 22.5 °C → accepted',
    )
  })

  it('says what was asked, and what the registers mean', () => {
    expect(requestInWords(request(), project)).toEqual({
      time: '08:41:05',
      device: 'AHU-1',
      request: 'FC04 read 30001',
      answer: '→ −13.3 °C',
      hasFailed: false,
    })
    expect(inWords({ table: 'holding', count: 2, registers: [1, 241] })).toBe(
      'FC03 read 40001 to 40002 → On, 24.1 °C',
    )
    // Nothing is known of the last two.
    expect(inWords({ count: 5, registers: [0, 241, 1, 7, 8] })).toBe(
      'FC04 read 30001 to 30005 → 0.0 °C, 24.1 °C, On and 2 more',
    )
    expect(inWords({ action: 'write', table: 'holding', address: 1, registers: [225] })).toBe(
      'FC06 write 40002 = 22.5 °C → accepted',
    )
  })

  it('tells a device that does not answer from one that refuses', () => {
    const failed = request({ answered: false, problem: 'no contact' })
    expect(requestInWords(failed, project)).toMatchObject({
      answer: 'no answer: no contact',
      hasFailed: true,
    })
    const late = { ...failed, problem: 'no answer within 1 s' }
    expect(requestInWords(late, project).answer).toBe('no answer within 1 s')
    expect(requestInWords({ ...failed, answered: true }, project).answer).toBe(
      'refused: no contact',
    )
  })

  it('keeps the last 200 requests, also when the BMS stops', () => {
    const requests = Array.from({ length: 210 }, (_, index) => request({ number: index + 1 }))
    const { feed } = runningFeed(state({ requests: requests.slice(0, 195) }))
    feed.receive(state({ requests: requests.slice(195) }))
    feed.ended('stopped')
    const numbers = knownBy(feed).requests.map((it) => it.number)
    expect([numbers.length, numbers[0], numbers.at(-1)]).toEqual([200, 11, 210])
  })
})

describe('the search for devices', () => {
  const found = (device: string, device_number: number, points = 1): AddressList => ({
    device,
    name: `The ${device}`,
    protocol: 'bacnet-ip',
    host: '127.0.0.1',
    port: 47808,
    device_number,
    points: Array.from({ length: points }, () => ({
      point: 'setpoint',
      access: 'read-write',
      kind: 'number',
      unit: null,
      min: 0,
      max: 1,
    })),
  })

  it('tells new devices from those that the BMS has, also over another protocol', () => {
    const [ahu, room] = project.devices
    if (!ahu || !room) throw new Error('A device is gone')
    // The BMS calls it something else, but the number says which it is.
    const known: Device = { ...room, id: 'lobby', protocol: 'bacnet-ip', device_number: 1002 }
    const devices = foundInWords(
      [
        found('ahu-1', 1001, 19),
        found('room-unit-1', 1002, 4),
        found('room-unit-2', 1003),
        found('no-points', 1004, 0),
      ],
      { ...project, devices: [ahu, known] },
    )
    expect(
      devices.map(({ list, about, note, canAdd }) => [list.device, about, note, canAdd]),
    ).toEqual([
      ['room-unit-2', 'device 1003, 1 point', '', true],
      [
        'ahu-1',
        'device 1001, 19 points',
        'The BMS reads it over Modbus TCP now. Trends, schedules and alarms go on when that changes.',
        true,
      ],
      ['room-unit-1', 'device 1002, 4 points', 'In the BMS already', false],
      ['no-points', 'device 1004, 0 points', '', false],
    ])
  })

  it('knows an OPC UA server by its address', () => {
    const [ahu] = project.devices
    if (!ahu) throw new Error('A device is gone')
    const { device_number, ...list } = found('chiller', 0, 2)
    const server = (port: number): AddressList => ({ ...list, protocol: 'opc-ua', port })
    const known: Device = { ...ahu, id: 'other', protocol: 'opc-ua', address: '127.0.0.1:4841' }
    const devices = foundInWords([server(4841), server(4842)], { ...project, devices: [known] })
    expect(devices.map(({ about, note, canAdd }) => [about, note, canAdd])).toEqual([
      ['127.0.0.1:4842, 2 points', '', true],
      ['127.0.0.1:4841, 2 points', 'In the BMS already', false],
    ])
  })

  it('gets the certificate of a server that nobody trusts yet', async () => {
    const { feed, sent } = runningFeed()
    const answer = feed.send({ type: 'browse-server', address: '127.0.0.1:4840' })
    const certificate = {
      fingerprint: '0123456789ab',
      name: 'A chiller',
      valid_from_ms: Date.UTC(2026, 0, 2),
      valid_until_ms: Date.UTC(2046, 11, 22),
    }
    feed.receive({ type: 'untrusted', id: sent[0]?.id ?? 0, certificate })
    expect(await answer).toEqual({ accepted: true, untrusted: certificate })
    expect(certificateInWords(certificate).map(({ value }) => value)).toEqual([
      'A chiller',
      '02 Jan 2026 to 22 Dec 2046',
      '0123 4567 89ab',
    ])
  })

  it('gets the devices as the answer to its command', async () => {
    const { feed, sent } = runningFeed()
    const answer = feed.send({ type: 'find-devices' })
    const [message] = sent
    const devices = [found('room-unit-2', 1003)]
    feed.receive({ type: 'found', id: message?.id ?? 0, devices })
    expect(await answer).toEqual({ accepted: true, found: devices })
  })
})

describe('the schedule', () => {
  it('shows the hours that most days have', () => {
    expect(usualHours(week)).toEqual({ unitStart: 4, start: 7, end: 19 })
    expect(usualHours({})).toBeUndefined()
    expect(leadInWords(week)).toContain('3 h before people come, and 4 h before on Monday')
  })

  it('opens every open day at another time, and starts the unit as long before as it did', () => {
    const later = withStart(week, 8.5)
    expect(later.monday).toEqual({ unit_start: '04:30', start: '08:30', end: '19:00' })
    expect(later.tuesday).toEqual({ unit_start: '05:30', start: '08:30', end: '19:00' })
    expect(Object.keys(later)).toEqual(['monday', 'tuesday', 'wednesday'])
  })

  it('never makes hours that the BMS refuses', () => {
    for (let hour = 0; hour <= 12; hour += 0.5) {
      const changes = [withStart(week, hour), withEnd(week, hour + 12), withLead(week, hour / 2)]
      for (const { monday, tuesday } of changes) {
        for (const hours of [monday, tuesday]) {
          if (!hours) throw new Error('A day is gone')
          expect(hours.unit_start <= hours.start && hours.start < hours.end).toBe(true)
          expect(hours.end <= '24:00').toBe(true)
        }
      }
    }
    const short = { monday: { unit_start: '10:00', start: '12:00', end: '12:30' } }
    expect(withStart(short, 12)).toEqual(short)
    expect(withEnd(short, 12)).toEqual(short)
  })

  it('gives the old week back when a slider is moved to its end and back', () => {
    const changes = [
      { change: withStart, back: 7 },
      { change: withEnd, back: 19 },
      { change: withLead, back: 3 },
    ]
    for (const { change, back } of changes) {
      for (const end of [0, 1, 24]) expect(change(change(week, end), back)).toEqual(week)
    }
    // A unit that runs for four hours before people come cannot start on the day before.
    expect(limitsOf(week)).toMatchObject({ start: { min: 4, max: 12 }, lead: { min: 0, max: 6 } })
    const early = withStart(week, 0)
    expect(early.monday).toEqual({ unit_start: '00:00', start: '04:00', end: '19:00' })
    expect(leadInWords(early)).toContain('It cannot start before midnight.')
    expect(limitsOf(early).lead.max).toBe(3)
    // One day with less time than the others.
    const uneven = { ...week, monday: { unit_start: '06:00', start: '07:00', end: '19:00' } }
    expect(withLead(withLead(uneven, 0), 3)).toEqual(uneven)
  })

  it('starts the unit earlier, and keeps the longer time on Monday', () => {
    const earlier = withLead(week, 3.5)
    expect(earlier.monday?.unit_start).toBe('02:30')
    expect(earlier.tuesday?.unit_start).toBe('03:30')
  })

  it('closes a day, and opens it again at the usual hours', () => {
    const closed = withDayChanged(week, 'tuesday')
    expect(Object.keys(closed)).toEqual(['monday', 'wednesday'])
    expect(withDayChanged(week, 'sunday').sunday).toEqual(week.tuesday)
    expect(withDayChanged(withDayChanged(week, 'monday'), 'monday', week.monday)).toEqual(week)
    expect(withDayChanged({}, 'friday')).toEqual({ friday: week.tuesday })
    expect(toTime(24)).toBe('24:00')
  })
})

describe('BmsProject', () => {
  let folder: string
  let project: BmsProject
  const list = {
    device: 'ahu-1',
    protocol: 'modbus-tcp',
    host: '127.0.0.1',
    port: 5021,
    points: [{ point: 'auto' }],
  }
  const at = (port: number) => new DevicesOnNetwork([`ahu-1 modbus-tcp 127.0.0.1:${String(port)}`])

  beforeEach(() => {
    folder = mkdtempSync(join(tmpdir(), 'bms-project-'))
    mkdirSync(join(folder, 'devices'))
    writeFileSync(join(folder, 'devices/ahu-1.json'), JSON.stringify(list))
    writeFileSync(join(folder, 'devices/ahu-1.csv'), 'not for the BMS')
    writeFileSync(join(folder, 'control.json'), 'control')
    writeFileSync(join(folder, 'project.json'), JSON.stringify({ name: 'Office' }))
    storeTrend(folder, 'before')
    project = new BmsProject(folder)
  })
  afterEach(() => {
    project.removeCopy()
    rmSync(folder, { recursive: true })
  })
  const portIn = (copy: string) =>
    (JSON.parse(readFileSync(join(copy, 'devices/ahu-1.json'), 'utf8')) as typeof list).port

  it('knows how long the BMS needs to read the devices once more', () => {
    const poll = { interval_s: 5, timeout_s: 1, tries: 3 }
    writeFileSync(join(folder, 'project.json'), JSON.stringify({ poll }))
    expect(project.timeToRead()).toBe(8000)
  })

  it('is the folder itself when the devices have their usual ports', async () => {
    expect(project.devices()).toEqual([{ id: 'ahu-1', protocol: 'modbus-tcp' }])
    expect(await project.at(at(5021))).toBe(folder)
    expect(await project.at(new DevicesOnNetwork([]))).toBe(folder)
    expect(project.hasUnsavedSettings()).toBe(false)
  })

  it('is one copy with the ports of each run when they have others', async () => {
    const copy = await project.at(at(61234))
    expect(copy).not.toBe(folder)
    expect(portIn(copy)).toBe(61234)
    expect(readFileSync(join(copy, 'control.json'), 'utf8')).toBe('control')
    expect(trendsIn(copy)).toEqual(['before'])
    expect(portIn(folder)).toBe(5021)

    // What the user has changed in the BMS stays when the building starts again.
    writeFileSync(join(copy, 'control.json'), 'changed')
    expect(await project.at(at(5021))).toBe(copy)
    expect(portIn(copy)).toBe(5021)
    expect(readFileSync(join(copy, 'control.json'), 'utf8')).toBe('changed')

    project.removeCopy()
    expect(existsSync(copy)).toBe(false)
  })

  it('saves the settings and trends of the copy in the folder, but not its ports', async () => {
    const copy = await project.at(at(61234))
    writeFileSync(join(copy, 'control.json'), 'changed')
    storeTrend(copy, 'after')
    expect(project.hasUnsavedSettings()).toBe(true)

    await project.save(false)
    expect(trendsIn(folder)).toEqual(['before', 'after'])
    expect(readFileSync(join(folder, 'control.json'), 'utf8')).toBe('control')

    await project.save(true)
    expect(readFileSync(join(folder, 'control.json'), 'utf8')).toBe('changed')
    expect(project.hasUnsavedSettings()).toBe(false)
    expect(portIn(folder)).toBe(5021)
  })

  it('goes to another folder with everything that the BMS has stored', async () => {
    const copy = await project.at(at(61234))
    writeFileSync(join(copy, 'control.json'), 'changed')
    storeTrend(copy, 'after')
    const other = join(folder, '../', `${basename(folder)}-other`)
    try {
      await project.saveTo(other)
      expect(readFileSync(join(other, 'control.json'), 'utf8')).toBe('changed')
      expect(portIn(other)).toBe(5021)
      expect(trendsIn(other)).toEqual(['before', 'after'])
      // So that the trends are no change to the building.
      expect(readFileSync(join(other, 'data/.gitignore'), 'utf8')).toBe('*\n')
    } finally {
      rmSync(other, { recursive: true, force: true })
    }
    // The first one is as it was.
    expect(readFileSync(join(folder, 'control.json'), 'utf8')).toBe('control')
    expect(trendsIn(folder)).toEqual(['before'])
  })
})

/** Adds a value to the trends in the project `folder`, as the BMS does. */
function storeTrend(folder: string, value: string): void {
  mkdirSync(join(folder, 'data'), { recursive: true })
  const file = new DatabaseSync(join(folder, 'data/trends.sqlite'))
  file.exec('PRAGMA journal_mode = WAL; CREATE TABLE IF NOT EXISTS samples (value TEXT)')
  file.prepare('INSERT INTO samples VALUES (?)').run(value)
  file.close()
}

function trendsIn(folder: string): unknown[] {
  const file = new DatabaseSync(join(folder, 'data/trends.sqlite'))
  const rows = file.prepare('SELECT value FROM samples').all()
  file.close()
  return rows.map(({ value }) => value)
}

it('says why the BMS did not start', async () => {
  vi.spyOn(process.stderr, 'write').mockReturnValue(true)
  // `node run <options>` stands in for the BMS: it looks for a program named "run".
  const bms = new BmsProcess(process.execPath, undefined, undefined, 'certificate.der')
  await expect(bms.startWith('folder', { port: 1, key: 'key' })).rejects.toThrow(
    /Cannot find module .*run/,
  )
  expect(bms.isRunning).toBe(false)
  vi.restoreAllMocks()
})

describe('a program that ends after it has started', () => {
  beforeEach(() => {
    vi.spyOn(process.stderr, 'write').mockReturnValue(true)
  })
  afterEach(() => {
    vi.restoreAllMocks()
  })

  /** Runs `script` in the place of the BMS. */
  class Script extends LocalProgram {
    readonly #script: string
    constructor(script: string, failed: (reason: string) => void) {
      super(process.execPath, failed)
      this.#script = script
    }
    protected prepare(key: string) {
      return { options: ['-e', this.#script], input: [key] }
    }
  }

  it('says why, although it had a port already', async () => {
    const failed = vi.fn()
    const script = "console.log(1); console.error('gain must be more than 0'); process.exitCode = 1"
    await expect(new Script(script, failed).start()).resolves.toMatchObject({ port: 1 })
    await vi.waitFor(() => {
      expect(failed).toHaveBeenCalledWith('gain must be more than 0')
    })
  })

  it('says nothing when it was asked to end', async () => {
    const failed = vi.fn()
    const program = new Script('console.log(1); process.stdin.resume()', failed)
    await program.start()
    await program.stop()
    // Longer than its last messages need.
    await new Promise((resolve) => setTimeout(resolve, 200))
    expect(program.isRunning).toBe(false)
    expect(failed).not.toHaveBeenCalled()
  })
})

it('shows nothing that comes from the core', () => {
  const source = join(import.meta.dirname, '../../src')
  const screens = join(source, 'renderer/ui/bms')
  const seen = new Set<string>()
  // The linter sees what these files import themselves. This also follows what that imports.
  const follow = (file: string) => {
    if (seen.has(file)) return
    seen.add(file)
    for (const [, path] of readFileSync(file, 'utf8').matchAll(/from '(\.[^']+)'/g)) {
      follow(`${join(dirname(file), path ?? '')}.ts`)
    }
  }
  follow(join(screens, 'index.ts'))
  follow(join(screens, 'connection.ts'))
  const files = [...seen].map((file) => relative(source, file).replaceAll('\\', '/'))
  expect(files).toContain('shared/bms-api.ts')
  expect(files.filter((file) => /\/state\/|\/scene\/|shared\/api\.ts/.test(file))).toEqual([])
})

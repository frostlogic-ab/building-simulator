import { describe, expect, it } from 'vitest'
import { openPorts, waitsFor } from '../../src/renderer/equipment/type'
import {
  firstMoment,
  withBms,
  type Building,
  type StateMessage,
} from '../../src/renderer/state/building'
import { buildingInWords, lastChanges, roomInWords } from '../../src/renderer/ui/details/building'
import { equipmentInWords, headline } from '../../src/renderer/ui/details/equipment'
import { howItWorks } from '../../src/renderer/ui/details/how'
import { networkInWords } from '../../src/renderer/ui/details/network'
import { prioritiesInWords } from '../../src/renderer/ui/details/priorities'
import { statusOf } from '../../src/renderer/ui/details/status'
import { formatValue } from '../../src/renderer/ui/details/words'
import { roomTrend, trendOf, Trends } from '../../src/renderer/ui/details/trends'
import type {
  ActivityEntry,
  Equipment,
  Model,
  PointValues,
  ProtocolName,
} from '../../src/shared/api'
import { fogMachine } from '../fixtures/fog-machine'
import { readRecording } from '../fixtures/recording'

const messages = readRecording().flatMap(({ received }) => (received ? [received] : []))
const model = messages.find((it) => it.type === 'model')
const first = messages.find((it) => it.type === 'state')
if (!model || !first) throw new Error('The recording has no building')

/** The recorded building at its start, with other values, activity and model. */
function building(
  points: Record<string, PointValues> = {},
  activity: ActivityEntry[] = [],
  changes: Partial<Model> = {},
): Building {
  return firstMoment(
    { ...model, ...changes } as Model,
    { ...first, points: { ...first?.points, ...points }, activity } as StateMessage,
  )
}

/** The recorded building with a type of equipment that the app has never heard of. */
const withFogMachine = (points: Record<string, PointValues> = {}) =>
  building({ ...fogMachine.values, ...points }, [], {
    equipment: [...model.equipment, fogMachine.equipment],
    points: [...model.points, ...fogMachine.points],
  })

const off = (who: string, time = '2026-01-12T19:00:00'): ActivityEntry => ({
  time,
  who,
  point: 'ahu-1/auto',
  change: 'write',
  old: true,
  new: false,
})
const on = (who: string): ActivityEntry => ({ ...off(who), old: false, new: true }) as ActivityEntry

const OFF = { 'ahu-1/auto': { commanded: false } }
const RUNNING = { 'ahu-1/running': { measured: true } }

describe('the status', () => {
  const status = (points: Record<string, PointValues>, activity: ActivityEntry[] = []) =>
    statusOf(building(points, activity), 'ahu-1')

  it('is running', () => {
    expect(status(RUNNING)).toEqual({ light: 'good', text: 'Running' })
  })

  it('says when a hand decides about a part of it', () => {
    const fan = { commanded: 30, true_value: 30, measured: 30, decider: 'hand' as const }
    expect(status({ ...RUNNING, 'ahu-1/supply-fan': fan }).text).toBe('Running, by hand')
  })

  it('is not running while it has yet to start', () => {
    expect(status({})).toEqual({ light: 'idle', text: 'Not running' })
  })

  it('is off when anyone but the BMS wrote that last', () => {
    for (const who of ['You', '127.0.0.1:50123']) {
      expect(status(OFF, [off('BMS'), on('BMS'), off(who)])).toEqual({ light: 'warn', text: 'Off' })
    }
    expect(status(OFF).text).toBe('Off')
  })

  it('is off by schedule when the BMS wrote that last', () => {
    expect(status(OFF, [off('You'), on('You'), off('BMS')])).toEqual({
      light: 'idle',
      text: 'Off by schedule',
    })
  })

  it('does not count what was written to something else', () => {
    const other = { ...off('You'), point: 'ahu-1/alarm-acknowledge' } as ActivityEntry
    expect(status(OFF, [off('BMS'), other]).text).toBe('Off by schedule')
  })

  it('is running again as soon as it is on, whoever stopped it', () => {
    expect(status(RUNNING, [off('BMS'), on('BMS')]).text).toBe('Running')
  })

  it('is frost protection, whatever else is asked for', () => {
    const frost = { 'ahu-1/frost-alarm': { measured: true } }
    const expected = { light: 'bad', text: 'Frost protection' }
    expect(status({ ...RUNNING, ...frost })).toEqual(expected)
    expect(status({ ...OFF, ...frost }, [off('BMS')])).toEqual(expected)
  })

  it('says that its own program has stopped', () => {
    const program = {
      equipment: 'ahu-1',
      port: 1,
      state: 'gone' as const,
      timing: 'in-step' as const,
      is_yours: false,
      message_count: 0,
      output: [],
      messages: [],
    }
    const now = { ...building(RUNNING), programs: [program] }
    expect(statusOf(now, 'ahu-1')).toEqual({ light: 'bad', text: 'Program stopped' })
  })

  it('is open or shut for a hand valve', () => {
    expect(statusOf(building(), 'shut-off-valve-1').text).toBe('Open')
    const shut = building({ 'shut-off-valve-1/open': { true_value: false } })
    expect(statusOf(shut, 'shut-off-valve-1')).toEqual({ light: 'warn', text: 'Shut' })
  })
})

describe('equipment that is not connected', () => {
  const without = (gone: string) =>
    building(RUNNING, [], { connections: model.connections.filter(({ id }) => id !== gone) })

  it('says so first, and in a list', () => {
    expect(statusOf(building(RUNNING), 'ahu-1').text).toBe('Running')
    const open = without('supply-air-duct')
    expect(statusOf(open, 'ahu-1')).toEqual({ light: 'warn', text: 'Not connected' })
    expect(headline(open, 'ahu-1')).toBe('Not connected')
    // It can do without its electricity and its network.
    expect(statusOf(open, 'room-unit-1').text).toBe('In operation')
  })

  it('says so too of what is connected only to that', () => {
    // The valve has lost its inlet, and the unit gets its water through the valve.
    const open = without('heating-supply-pipe-1')
    expect(openPorts(open.model, 'ahu-1')).toEqual([])
    expect(waitsFor(open.model, 'ahu-1').sort()).toEqual(['heat-source-1', 'shut-off-valve-1'])
    expect(statusOf(open, 'ahu-1')).toEqual({ light: 'warn', text: 'Not connected' })
    expect(headline(open, 'ahu-1')).toBe('Not connected')
    expect(waitsFor(open.model, 'room-unit-1')).toEqual([])
    expect(waitsFor(building().model, 'ahu-1')).toEqual([])
  })
})

describe('a piece of equipment', () => {
  it('has the commanded, true and measured value of each point', () => {
    const words = equipmentInWords(
      building({
        'ahu-1/heating-valve': { commanded: 40, true_value: 31.4, measured: 31, decider: 'auto' },
        'ahu-1/supply-air': { true_value: 21.04, measured: 21.2 },
        'ahu-1/outdoor-air': { true_value: -10.02, measured: -9.9 },
      }),
      'ahu-1',
    )
    expect(words).toMatchObject({ code: 'AHU-1', name: 'Air handling unit', place: 'Plant space' })
    const row = (name: string) => words?.rows.find((it) => it.name === name)
    expect(row('Heating valve')).toMatchObject({
      commanded: '40 %',
      true: '31 %',
      measured: '31 %',
    })
    // What is asked of the supply air is in its setpoint.
    expect(row('Supply air')).toMatchObject({
      commanded: '24.0 °C',
      true: '21.0 °C',
      measured: '21.2 °C',
    })
    expect(row('Outdoor air')).toMatchObject({
      commanded: '–',
      true: '−10.0 °C',
      measured: '−9.9 °C',
    })
    expect(row('Fan speed setpoint')).toMatchObject({
      commanded: '100 %',
      true: '–',
      measured: '–',
    })
  })

  it('shows every point once', () => {
    for (const { id } of model.equipment) {
      const words = equipmentInWords(building(), id)
      const shown = [...(words?.rows ?? []), ...(words?.facts ?? [])].map((it) => it.id)
      const points = model.points.map((it) => it.id).filter((it) => it.startsWith(`${id}/`))
      // The setpoint of the supply air, or of the room, is in the row of its sensor.
      const inOther = points.filter((it) => !shown.includes(it))
      expect(inOther).toEqual(
        { 'ahu-1': ['ahu-1/supply-air-setpoint'], 'room-unit-1': ['room-unit-1/setpoint'] }[id] ??
          [],
      )
      expect(new Set(shown).size).toBe(shown.length)
    }
  })

  it('says who decides about an actuator, unless that is its controller', () => {
    const valve = { commanded: 80, true_value: 0, measured: 0 }
    const decider = (it: PointValues['decider']) =>
      equipmentInWords(
        building({ 'ahu-1/heating-valve': { ...valve, ...(it && { decider: it }) } }),
        'ahu-1',
      )?.rows.find(({ name }) => name === 'Heating valve')?.decider
    expect(decider('auto')).toBe('')
    expect(decider('hand')).toBe('By hand')
    expect(decider('protection')).toBe('Protection')
  })

  it('has its switches and alarms in words', () => {
    const facts = equipmentInWords(building(RUNNING), 'ahu-1')?.facts
    expect(facts).toContainEqual({ id: 'ahu-1/running', name: 'Running', value: 'Yes' })
    expect(facts).toContainEqual({ id: 'ahu-1/frost-alarm', name: 'Frost alarm', value: 'No' })
    expect(facts).toContainEqual({ id: 'ahu-1/auto', name: 'Auto', value: 'On' })
  })

  it('is nothing when it is not in the building', () => {
    expect(equipmentInWords(building(), 'ahu-2')).toBeUndefined()
  })
})

describe('equipment of a type that the app does not know', () => {
  it('has all its values, built from its points', () => {
    expect(equipmentInWords(withFogMachine(), 'fog-1')).toEqual({
      code: 'FOG-1',
      name: 'Fog machine',
      place: 'Open office',
      status: { light: 'good', text: 'Running' },
      keys: [],
      rows: [
        {
          id: 'fog-1/fog-density',
          name: 'Fog density',
          commanded: '60 g/m³',
          true: '42 g/m³',
          measured: '44 g/m³',
          decider: '',
        },
        {
          id: 'fog-1/nozzle',
          name: 'Nozzle',
          commanded: '75 %',
          true: '50 %',
          measured: '49 %',
          decider: '',
        },
        {
          id: 'fog-1/tank-level',
          name: 'Tank level',
          commanded: '–',
          true: '3.21 l',
          measured: '3.20 l',
          decider: '',
        },
      ],
      facts: [
        { id: 'fog-1/on', name: 'On', value: 'On' },
        { id: 'fog-1/tank-empty-alarm', name: 'Tank empty alarm', value: 'No' },
      ],
    })
  })

  it('has a status', () => {
    const now = withFogMachine({ 'fog-1/on': { commanded: false } })
    expect(statusOf(now, 'fog-1').text).toBe('Off')
  })

  it('has a chart of what it holds at its setpoint', () => {
    expect(trendOf(withFogMachine(), 'fog-1')).toEqual({
      title: 'Fog density',
      unit: 'g/m³',
      decimals: 0,
      lines: [
        { name: 'True', point: 'fog-1/fog-density', version: 'true_value' },
        { name: 'Commanded', point: 'fog-1/fog-density-setpoint', version: 'commanded' },
      ],
    })
  })

  it('has something to tell about each point', () => {
    const steps = howItWorks(withFogMachine(), 'fog-1')
    expect(steps.map(({ title }) => title)).toEqual([
      'Fog density',
      'Fog density setpoint',
      'Nozzle',
      'On',
      'Tank empty alarm',
      'Tank level',
    ])
    expect(steps.every(({ text }) => text !== '')).toBe(true)
    expect(steps.find(({ id }) => id === 'nozzle')?.live).toEqual([
      { id: 'fog-1/nozzle', name: 'Commanded', value: '75 %' },
      { id: 'fog-1/nozzle', name: 'True', value: '50 %' },
      { id: 'fog-1/nozzle', name: 'Measured', value: '49 %' },
    ])
  })

  it('is in the list of its room', () => {
    expect(roomInWords(withFogMachine(), 'room-1')?.equipment).toContainEqual({
      id: 'fog-1',
      name: 'Fog machine',
      code: 'FOG-1',
      value: '44 g/m³',
    })
  })
})

describe('how it works', () => {
  it('has a text and the live numbers for each part of the unit', () => {
    const now = building({
      'ahu-1/heating-valve': { commanded: 40, true_value: 31, measured: 30 },
      'ahu-1/after-wheel': { true_value: 14.2, measured: 14 },
      'ahu-1/wheel': { commanded: 100, true_value: 100, measured: 100 },
    })
    const steps = howItWorks(now, 'ahu-1')
    expect(steps.map(({ title }) => title)).toEqual([
      'Outdoor damper',
      'Supply filter',
      'Wheel',
      'Supply fan',
      'Coil',
      'Heating valve',
      'Extract filter',
      'Extract fan',
      'Exhaust damper',
      'Frost protection',
    ])
    expect(steps.every(({ text }) => text !== '')).toBe(true)
    const live = (id: string) =>
      steps.find((it) => it.id === id)?.live.map(({ name, value }) => `${name} ${value}`)
    expect(live('heating-valve')).toEqual(['Open 31 %'])
    expect(live('wheel')).toEqual(['Speed 100 %', 'After wheel 14.2 °C'])
    expect(live('coil')).toEqual([
      'Coil return water 20.0 °C',
      'Supply air 21.0 °C',
      'Supply duct pressure 0 Pa',
    ])
  })

  it('tells what a radiator does, and how warm its water comes and leaves', () => {
    const place = { position: { x_m: 1, y_m: 1, z_m: 1 }, rotation_deg: 0 }
    const radiator = { id: 'radiator-1', name: 'Radiator', type: 'radiator', ...place }
    const flows = { 'radiator-1/radiator/water': { flow: 0.02, start: 54.6, end: 41.2 } }
    const warm = firstMoment(
      { ...model, equipment: [...model.equipment, radiator] },
      { ...first, flows },
    )
    const [valve, panel] = howItWorks(warm, 'radiator-1')
    expect(valve?.title).toBe('Valve')
    expect(panel?.text).toContain('heats the room')
    expect(panel?.live.map(({ name, value }) => `${name} ${value}`)).toEqual([
      'Water in 54.6 °C',
      'Water out 41.2 °C',
    ])
  })

  it('tells what a ceiling panel does, how warm its plate is and what it gives the room', () => {
    const place = { position: { x_m: 1, y_m: 1, z_m: 3 }, rotation_deg: 0 }
    const added = { id: 'ceiling-panel-1', name: 'Panel', type: 'ceiling-panel', ...place }
    const point = (id: string, unit: string) => ({
      ...model.points.find(({ kind }) => kind === 'sensor'),
      id: `ceiling-panel-1/${id}`,
      equipment: 'ceiling-panel-1',
      range: { unit, min: 0, max: 60 },
    })
    const now = building(
      {
        'ceiling-panel-1/plate-temperature': { true_value: 47.8 },
        'ceiling-panel-1/heat-to-room': { true_value: 0.62 },
      },
      [],
      {
        equipment: [...model.equipment, added],
        points: [
          ...model.points,
          point('plate-temperature', '°C'),
          point('heat-to-room', 'kW'),
        ] as Model['points'],
      },
    )
    const [valve, panel] = howItWorks(now, 'ceiling-panel-1')
    expect(valve?.title).toBe('Valve')
    expect(panel?.text).toContain('It radiates down on people and goods')
    expect(panel?.live.map(({ name, value }) => `${name} ${value}`)).toEqual([
      'Plate temperature 47.8 °C',
      'Heat to room 0.6 kW',
    ])
  })

  it('tells how each sensor of a weather station works', () => {
    const place = { position: { x_m: 1, y_m: 1, z_m: 9 }, rotation_deg: 0 }
    const station = { id: 'weather-1', name: 'Weather', type: 'weather-station', ...place }
    const point = (id: string, unit: string) => ({
      ...model.points.find(({ kind }) => kind === 'sensor'),
      id: `weather-1/${id}`,
      equipment: 'weather-1',
      range: { unit, min: 0, max: 60 },
    })
    const steps = howItWorks(
      building({}, [], {
        equipment: [...model.equipment, station],
        points: [...model.points, point('wind-speed', 'm/s'), point('sun', 'W/m²')],
      } as Partial<Model>),
      'weather-1',
    )
    expect(steps.map(({ text }) => text)).toEqual([
      expect.stringContaining('cups'),
      expect.stringContaining('dome'),
    ])
  })

  it('shows each sensor of the unit once', () => {
    const shown = howItWorks(building(), 'ahu-1').flatMap(({ live }) => live.map(({ id }) => id))
    for (const { id, kind } of model.points) {
      if (kind !== 'sensor' || !id.startsWith('ahu-1/')) continue
      expect(shown.filter((it) => it === id)).toHaveLength(1)
    }
  })
})

describe('the charts', () => {
  const at = (seconds: number, celsius: number): Building => ({
    ...building({ 'ahu-1/supply-air': { true_value: celsius, measured: 0 } }),
    seconds,
  })

  it('know the past of equipment that was not opened yet', () => {
    const trends = new Trends()
    for (let hour = 0; hour <= 30; hour += 1) trends.add(at(hour * 3600, hour))
    const [line, setpoint] = trendOf(at(0, 0), 'ahu-1')?.lines ?? []
    if (!line || !setpoint) throw new Error('The unit has no chart')
    const samples = trends.samplesOf(line)
    expect(samples[0]).toEqual({ seconds: 6 * 3600, value: 6 })
    expect(samples.at(-1)).toEqual({ seconds: 30 * 3600, value: 30 })
    expect(trends.samplesOf(setpoint).at(-1)?.value).toBe(24)
  })

  it('end at the value now, also between two samples', () => {
    const trends = new Trends()
    const [line] = trendOf(at(0, 0), 'ahu-1')?.lines ?? []
    if (!line) throw new Error('The unit has no chart')
    expect(trends.samplesOf(line)).toEqual([])
    const shown = [at(0, 20), at(1, 25), at(2, 28)].map((now) => {
      trends.add(now)
      return trends.samplesOf(line)
    })
    expect(shown).toEqual([
      [{ seconds: 0, value: 20 }],
      [
        { seconds: 0, value: 20 },
        { seconds: 1, value: 25 },
      ],
      [
        { seconds: 0, value: 20 },
        { seconds: 2, value: 28 },
      ],
    ])
  })

  it('show the temperature of a room with its setpoint', () => {
    expect(roomTrend(building(), 'room-1')).toMatchObject({
      title: 'Temperature',
      lines: [{ point: 'room-unit-1/room-temperature' }, { point: 'room-unit-1/setpoint' }],
    })
  })

  it('are left out for what has no numbers', () => {
    expect(trendOf(building(), 'shut-off-valve-1')).toBeUndefined()
    expect(trendOf(building(), 'heat-source-1')).toBeUndefined()
  })
})

describe('a room and the whole building', () => {
  it('have their temperatures', () => {
    const now = building({
      'room-unit-1/room-temperature': { true_value: 20.96, measured: 21.2 },
      'room-unit-1/co2': { true_value: 1070.5, measured: 1090 },
    })
    expect(roomInWords(now, 'room-1')).toMatchObject({
      name: 'Open office',
      area: '100 m²',
      temperature: '21.0 °C',
      values: [
        { name: 'Measured', value: '21.2 °C' },
        { name: 'Setpoint', value: '21.0 °C' },
        { name: 'CO₂', value: '1090 ppm' },
        { name: 'Ceiling height', value: '3.0 m' },
      ],
      equipment: [{ id: 'room-unit-1', name: 'Room unit', value: '21.2 °C' }],
    })
    expect(buildingInWords(now)).toMatchObject({ rooms: '21.0 °C', outdoors: '−10.0 °C' })
  })

  it('has a value for a list', () => {
    expect(headline(building(), 'shut-off-valve-1')).toBe('Open')
    expect(headline(building(), 'heat-source-1')).toBe('')
  })
})

describe('who decides', () => {
  const POINT = 'ahu-1/supply-air-setpoint'
  const written = [
    { priority: 8, value: 18, who: '127.0.0.1:50001' },
    { priority: 16, value: 22, who: '127.0.0.1:50002' },
  ]
  const asked = (what: typeof written, points: Record<string, PointValues> = {}): Building => ({
    ...building(points),
    priorities: new Map([[POINT, { default: 24, written: what }]]),
  })

  it('has the strongest first, which is in force, and the default value last', () => {
    const named = withBms(asked(written), new Set(['127.0.0.1:50002']))
    const [point, ...others] = prioritiesInWords(named, 'ahu-1')
    expect(others).toEqual([])
    expect(point?.name).toBe('Supply air setpoint')
    expect(point?.rows.map(({ id, ...row }) => row)).toEqual([
      { priority: 8, who: '127.0.0.1:50001', value: '18.0 °C', isInForce: true },
      { priority: 16, who: 'BMS', value: '22.0 °C', isInForce: false },
      { who: 'Default value', value: '24.0 °C', isInForce: false },
    ])
  })

  it('has the default value in force when nobody has written', () => {
    const rows = prioritiesInWords(asked([]), 'ahu-1')[0]?.rows
    expect(rows?.map(({ who, isInForce }) => [who, isInForce])).toEqual([['Default value', true]])
  })

  it('says when a protection or a hand is stronger than all of them', () => {
    const held = { commanded: 0, decider: 'protection' as const }
    const point = prioritiesInWords(asked(written, { [POINT]: held }), 'ahu-1')[0]
    expect(point?.overruled).toBe('Held by its protection, so none of these counts now')
    expect(point?.rows.some(({ isInForce }) => isInForce)).toBe(false)
  })

  it('has nothing for other equipment', () => {
    expect(prioritiesInWords(asked(written), 'room-unit-1')).toEqual([])
  })
})

describe('the network', () => {
  const values = {
    'ahu-1/supply-air': { true_value: 24.2, measured: 24.123 },
    'ahu-1/supply-air-setpoint': { commanded: 24 },
    'ahu-1/heating-valve': { commanded: 80, true_value: 22, measured: 22.5 },
    'ahu-1/auto': { commanded: true },
  }

  it('says where a device is, and what a program reads in each register', () => {
    const { rows, ...device } = networkInWords(building(values), 'ahu-1', true) ?? { rows: [] }
    const address = model.network.find((it) => it.device === 'ahu-1')
    expect(device).toEqual({
      protocols: [
        {
          id: 'modbus-tcp',
          name: 'Modbus TCP',
          isOn: true,
          address: `127.0.0.1:${String(address?.port)}`,
          addressForOthers: '',
          problem: '',
        },
        {
          id: 'bacnet-ip',
          name: 'BACnet/IP',
          isOn: false,
          address: '',
          addressForOthers: '',
          problem: '',
        },
        {
          id: 'opc-ua',
          name: 'OPC UA',
          isOn: false,
          address: '',
          addressForOthers: '',
          problem: '',
        },
      ],
      canChoose: true,
      answers: true,
      own: false,
      shown: 'modbus-tcp',
      placeName: 'Register',
    })
    expect(rows).toHaveLength(address?.points.length ?? 0)
    const row = (name: string) => {
      const found = rows.find((it) => it.name === name)
      return [found?.place, found?.access, found?.value]
    }
    expect(row('Supply air')).toEqual(['30003', 'read', '24.1 °C'])
    expect(row('Heating valve')).toEqual(['30009', 'read', '22.5 %'])
    expect(row('Supply air setpoint')).toEqual(['40002', 'write', '24.0 °C'])
    expect(row('Auto')).toEqual(['40001', 'write', 'On'])
  })

  it('knows which device answers with its own program, and no values of that', () => {
    const network = model.network.map((it) =>
      it.device === 'ahu-1' ? { ...it, own_server: true } : it,
    )
    const own: Building = { ...building(values), model: { ...model, network } }
    const unit = networkInWords(own, 'ahu-1', true)
    expect(unit?.own).toBe(true)
    expect(unit?.canChoose).toBe(false)
    expect(unit?.protocols.map(({ name }) => name)).toEqual(['Modbus TCP'])
    const supplyAir = unit?.rows.find((it) => it.name === 'Supply air')
    expect(supplyAir).toEqual({
      id: 'ahu-1/supply-air',
      place: '30003',
      name: 'Supply air',
      access: 'read',
    })
    expect(networkInWords(own, 'room-unit-1', true)?.own).toBe(false)
  })

  it('shows the objects of a device that speaks BACnet, with the same values', () => {
    const now = building({ 'room-unit-1/room-temperature': { true_value: 21.4, measured: 21.3 } })
    const rowOf = (chosen: ProtocolName) => {
      const unit = networkInWords(now, 'room-unit-1', true, chosen)
      expect(unit?.shown).toBe(chosen)
      return unit?.rows.find((it) => it.name === 'Room temperature')
    }
    expect(rowOf('modbus-tcp')).toMatchObject({ place: '30001', value: '21.3 °C' })
    expect(rowOf('bacnet-ip')).toMatchObject({ place: 'AI:1', value: '21.3 °C' })
    // The air handling unit does not speak it.
    expect(networkInWords(now, 'ahu-1', true, 'bacnet-ip')?.shown).toBe('modbus-tcp')
  })

  it('shows the nodes of a device that speaks OPC UA, with the same values', () => {
    const [unit] = model.network.filter((it) => it.device === 'room-unit-1')
    if (!unit) throw new Error('the room unit is not on the network')
    const point = { point: 'room-temperature', access: 'read', kind: 'number', unit: '°C' } as const
    const node = { ...point, node_id: 'ns=2;s=room-temperature', data_type: 'Double' }
    const opcUa = { ...unit, protocol: 'opc-ua', port: 4841 } as const
    const network = [{ ...opcUa, points: [{ ...node, min: 0, max: 50 }] }]
    const now = building({ 'room-unit-1/room-temperature': { true_value: 21.4, measured: 21.3 } })
    const shown = networkInWords({ ...now, model: { ...model, network } }, 'room-unit-1', true)
    expect(shown?.placeName).toBe('Node')
    expect(shown?.rows).toMatchObject([{ place: 's=room-temperature', value: '21.3 °C' }])
    expect(shown?.protocols.at(-1)).toMatchObject({ isOn: true, address: '127.0.0.1:4841' })
  })

  /** The room unit has unit number 3 behind a gateway, and the air handling unit number 1. */
  const behindGateway = (silent: string[] = []): Building => {
    const units: Record<string, number> = { 'ahu-1': 1, 'room-unit-1': 3 }
    const devices = [
      { unit_number: 3, device: 'room-unit-1' },
      { unit_number: 1, device: 'ahu-1' },
    ]
    const [unit] = model.equipment
    if (!unit) throw new Error('There is no equipment')
    const gateway: Equipment = { ...unit, id: 'gateway-1', name: 'Gateway 1', devices }
    const network = model.network.map((it) => {
      const unit_number = units[it.device]
      if (it.protocol !== 'modbus-tcp' || unit_number === undefined) return it
      return { ...it, port: 5022, unit_number, gateway: 'gateway-1', network_host: '192.168.1.20' }
    })
    const equipment = [...model.equipment, gateway]
    return { ...building(values), silent, model: { ...model, equipment, network } }
  }

  it('shows the port and the unit number of a device behind a gateway', () => {
    const unit = networkInWords(behindGateway(), 'room-unit-1', true)
    expect(unit?.behind).toBe('Gateway 1')
    expect(unit?.protocols[0]?.address).toBe('Unit 3 at 127.0.0.1:5022')
    expect(unit?.protocols[0]?.addressForOthers).toBe('Unit 3 at 192.168.1.20:5022')
    // It keeps its own place over BACnet.
    expect(unit?.protocols[1]?.address).toMatch(/^Device 1002 at /)
    expect(networkInWords(building(values), 'room-unit-1', true)).not.toHaveProperty('behind')
  })

  it('shows the port of a gateway, and the devices behind it by unit number', () => {
    const shown = (silent: string[], isRunning = true) => {
      const it = networkInWords(behindGateway(silent), 'gateway-1', isRunning)
      return [it?.answers, it?.rows.map(({ place, name, value }) => [place, name, value])]
    }
    const [ahu, room] = ['ahu-1', 'room-unit-1'].map(
      (id) => model.equipment.find((it) => it.id === id)?.name,
    )
    const rows = (first: string, second: string) => [
      ['1', ahu, first],
      ['3', room, second],
    ]
    expect(shown([])).toEqual([true, rows('Answers', 'Answers')])
    expect(shown(['room-unit-1'])).toEqual([true, rows('Answers', 'Silent')])
    const all = ['gateway-1', 'ahu-1', 'room-unit-1']
    expect(shown(all)).toEqual([false, rows('Silent', 'Silent')])
    expect(shown([], false)).toEqual([false, rows('Silent', 'Silent')])

    const gateway = networkInWords(behindGateway(), 'gateway-1', true)
    expect(gateway?.canChoose).toBe(false)
    expect(gateway?.protocols).toMatchObject([
      { address: '127.0.0.1:5022', addressForOthers: '192.168.1.20:5022' },
    ])
  })

  it('says where other computers find a device, and why they do not', () => {
    const network = model.network.map((it) =>
      it.protocol === 'bacnet-ip' ? { ...it, network_host: '192.168.1.20' } : it,
    )
    const open: Building = {
      ...building(),
      model: { ...model, network },
      open_on: '192.168.1.20',
      not_served: [
        {
          device: 'room-unit-1',
          protocol: 'modbus-tcp',
          only_from_network: true,
          reason: 'another program already uses 192.168.1.20:5022',
        },
      ],
    }
    const [modbus, bacnet] = networkInWords(open, 'room-unit-1', true)?.protocols ?? []
    expect(modbus?.addressForOthers).toBe('')
    expect(modbus?.problem).toBe(
      'Other computers cannot reach it: another program already uses 192.168.1.20:5022.',
    )
    expect(bacnet?.addressForOthers).toMatch(/^Device 1002 at 192\.168\.1\.20:\d+$/)
  })

  it('still lets the user choose when a device speaks nothing', () => {
    const equipment = model.equipment.map((it) =>
      it.id === 'ahu-1' ? { ...it, protocols: [] } : it,
    )
    const network = model.network.filter(({ device }) => device !== 'ahu-1')
    const silenced: Building = { ...building(), model: { ...model, equipment, network } }
    const unit = networkInWords(silenced, 'ahu-1', true)
    expect(unit).toMatchObject({ canChoose: true, answers: false, rows: [] })
    expect(unit?.protocols.map(({ isOn }) => isOn)).toEqual([false, false, false])
  })

  it('has nothing to say of equipment without points on the network', () => {
    expect(networkInWords(building(), 'heat-source-1', true)).toBeUndefined()
  })

  it('knows when a device does not answer', () => {
    const silent: Building = { ...building(), silent: ['ahu-1'] }
    expect(networkInWords(silent, 'ahu-1', true)?.answers).toBe(false)
    expect(networkInWords(silent, 'room-unit-1', true)?.answers).toBe(true)
    // The core serves the devices.
    expect(networkInWords(building(), 'room-unit-1', false)?.answers).toBe(false)
  })
})

describe('the activity list', () => {
  const time = '2026-01-12T07:30:12'

  it('has the newest change first, with who made it', () => {
    const entries: ActivityEntry[] = [
      off('BMS', time),
      { time, who: 'You', point: 'ahu-1/heating-valve', change: 'hand', old: 22.19, new: 80 },
    ]
    expect(lastChanges(building({}, entries), 7)).toEqual([
      { time: '07:30', who: 'You', what: 'AHU-1 heating valve', change: '22 % → 80 %, in Hand' },
      { time: '07:30', who: 'BMS', what: 'AHU-1 auto', change: 'On → Off' },
    ])
    expect(lastChanges(building({}, entries), 1)).toHaveLength(1)
  })

  it('has changes of the building too', () => {
    const entries: ActivityEntry[] = [
      {
        time,
        who: 'You',
        change: 'size',
        equipment: 'ahu-1',
        size: 'air-flow',
        old: 150,
        new: 200,
      },
      { time, who: 'You', change: 'added', equipment: 'heater-1', undo: true },
    ]
    expect(lastChanges(building({}, entries), 7)).toEqual([
      { time: '07:30', who: 'You', what: 'Heater 1', change: 'Added, undo' },
      { time: '07:30', who: 'You', what: 'AHU-1 air flow', change: '150 l/s → 200 l/s' },
    ])
  })

  it('names the types of what was replaced', () => {
    const replaced = { change: 'replaced', old: 'electric-heater', new: 'radiator' } as const
    const entries: ActivityEntry[] = [{ time, who: 'You', equipment: 'heater-1', ...replaced }]
    expect(lastChanges(building({}, entries), 1)[0]).toMatchObject({
      what: 'Heater 1',
      change: 'Electric heater → Radiator',
    })
  })
})

describe('a value', () => {
  it('that is a choice has the name of its state, and doors are counted', () => {
    const defrost = { unit: '', min: 1, max: 2, states: ['None', 'Melting'] }
    expect(formatValue(2, defrost)).toBe('Melting')
    expect(formatValue(0.95, { unit: '', min: 0, max: 1 })).toBe('0.95')
    const doors = { unit: 'doors', min: 0, max: 100 }
    expect([0, 1, 3].map((it) => formatValue(it, doors))).toEqual(['0 doors', '1 door', '3 doors'])
  })
})

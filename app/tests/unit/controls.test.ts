import { describe, expect, it } from 'vitest'
import { firstMoment, type Building, type StateMessage } from '../../src/renderer/state/building'
import { Store } from '../../src/renderer/state/store'
import type { Outcome } from '../../src/renderer/state/commands'
import { Changes } from '../../src/renderer/ui/changes'
import { Asked } from '../../src/renderer/ui/details/asked'
import { changesFrom, lastChanges } from '../../src/renderer/ui/details/building'
import {
  buildingSwitches,
  conditions,
  type Control,
  equipmentControls,
  roomControls,
  weatherCredit,
} from '../../src/renderer/ui/details/controls'
import { View } from '../../src/renderer/ui/view'
import type {
  ActivityEntry,
  ClientMessage,
  Command,
  Model,
  PointValues,
  WeatherNow,
} from '../../src/shared/api'
import { readRecording } from '../fixtures/recording'

const messages = readRecording().flatMap(({ received }) => (received ? [received] : []))
const model = messages.find((it) => it.type === 'model')
const first = messages.find((it) => it.type === 'state')
if (!model || !first) throw new Error('The recording has no building')

const time = '2026-01-12T07:30:12'

/** The recorded building at its start, with other values and activity. */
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

/** One of `controls`, which has to be there. */
function control<Kind extends Control['kind']>(
  controls: readonly Control[],
  kind: Kind,
  name: string,
): Extract<Control, { kind: Kind }> {
  const found = controls.find((it) => it.kind === kind && it.name === name)
  if (!found) throw new Error(`There is no ${kind} "${name}"`)
  return found as Extract<Control, { kind: Kind }>
}

const names = (controls: readonly Control[]) => controls.map(({ name }) => name)

const FANS = ['ahu-1/supply-fan', 'ahu-1/extract-fan'] as const
const fansInHand = (value: number) =>
  Object.fromEntries(
    FANS.map((id) => [
      id,
      { commanded: value, true_value: value, measured: value, decider: 'hand' as const },
    ]),
  )

const hand = (point: ActivityEntry & { change: 'hand' }): ActivityEntry => point
const inHand = (point: `${string}/${string}`, old: number, now: number): ActivityEntry =>
  hand({ time, who: 'You', change: 'hand', point, old, new: now })

/** Both fans of the unit get `factor` times their size. */
function resized(factor: number, before = 1, undo = false): ActivityEntry[] {
  const { sizes = {} } = model?.equipment.find(({ id }) => id === 'ahu-1') ?? {}
  return Object.entries(sizes)
    .filter(([id]) => id.includes('fan'))
    .map(([size, { value }]) => ({
      time,
      who: 'You',
      change: 'size',
      equipment: 'ahu-1',
      size,
      old: Number(value) * before,
      new: Number(value) * factor,
      ...(undo && { undo }),
    }))
}

describe('the controls of a unit', () => {
  it('are there for all that can be changed', () => {
    expect(names(equipmentControls(building(), 'ahu-1'))).toEqual([
      'Unit running',
      'Fan control',
      'Supply air setpoint',
      'Fan size',
      'Heating coil size',
      'Heat recovery wheel',
      'Heating shut-off valve',
    ])
    expect(equipmentControls(building(), 'nothing')).toEqual([])
  })

  it('switch the unit and shut its hand valve', () => {
    const controls = equipmentControls(building({ 'ahu-1/auto': { commanded: true } }), 'ahu-1')
    const unit = control(controls, 'switch', 'Unit running')
    expect(unit.isOn).toBe(true)
    expect(unit.command(false)).toEqual({ type: 'write', point: 'ahu-1/auto', value: false })
    const valve = control(controls, 'switch', 'Heating shut-off valve')
    expect(valve.isOn).toBe(true)
    expect(valve.command(false)).toEqual({
      type: 'change-physically',
      point: 'shut-off-valve-1/open',
      value: false,
    })
  })

  it('give an electric heater its size in kW, and its room both setpoints', () => {
    const range = { unit: '°C', min: 5, max: 35 }
    const heater = {
      id: 'heater-1',
      name: 'Heater',
      type: 'electric-heater',
      room: 'room-1',
      position: { x_m: 6, y_m: 4, z_m: 0 },
      rotation_deg: 0,
      sizes: { power: { value: 2, unit: 'kW' } },
    }
    const { model: before } = building()
    const now = building(
      {
        'heater-1/on': { commanded: true },
        'heater-1/setpoint': { commanded: 21 },
        'heater-1/room-temperature': { true_value: 21, measured: 21 },
      },
      [],
      {
        equipment: [...before.equipment, heater],
        points: [
          ...before.points,
          { id: 'heater-1/room-temperature', kind: 'sensor', writable: false, range },
          { id: 'heater-1/on', kind: 'setpoint', writable: true },
          { id: 'heater-1/setpoint', kind: 'setpoint', writable: true, range },
        ],
      },
    )
    const controls = equipmentControls(now, 'heater-1')
    expect(names(controls)).toEqual(['Switched on', 'Setpoint', 'Size'])
    const size = control(controls, 'slider', 'Size')
    expect([size.value, size.min, size.max, size.format(2.5)]).toEqual([2, 0.5, 6, '2.5 kW'])
    expect(size.command(3)).toEqual({
      type: 'resize',
      equipment: 'heater-1',
      sizes: { power: 3 },
    })
    expect(names(roomControls(building(), 'room-1'))).toEqual(['Setpoint', 'People'])
    expect(names(roomControls(now, 'room-1'))).toEqual([
      'Setpoint, Room unit',
      'Setpoint, Heater',
      'People',
    ])
  })

  it('have the setpoint of the room, and the split of the heat, for a ceiling panel', () => {
    const place = { position: { x_m: 1, y_m: 1, z_m: 3 }, rotation_deg: 0 }
    const panel = { id: 'panel-1', name: 'Panel', type: 'ceiling-panel', ...place }
    const settings = { radiation: { value: 65, unit: '%' } }
    const status = {
      ...model.points.find(({ kind }) => kind === 'sensor'),
      id: 'room-unit-1/radiator-valve',
      equipment: 'room-unit-1',
      kind: 'status',
    }
    const withPanel = (room: string) =>
      building({}, [], {
        equipment: [...model.equipment, { ...panel, room, settings }],
        points: [...model.points, status] as Model['points'],
      })
    const controls = equipmentControls(withPanel('room-1'), 'panel-1')
    expect(names(controls)).toEqual(['Room setpoint', 'Heat by radiation'])
    expect(control(controls, 'slider', 'Room setpoint').command(23)).toEqual({
      type: 'write',
      point: 'room-unit-1/setpoint',
      value: 23,
    })
    const split = control(controls, 'slider', 'Heat by radiation')
    expect([split.value, split.min, split.max, split.format(80)]).toEqual([65, 40, 95, '80 %'])
    expect(split.command(80)).toEqual({
      type: 'change-setting',
      equipment: 'panel-1',
      setting: 'radiation',
      value: 80,
    })
    // Nothing in another room tells its valve what to do.
    expect(names(equipmentControls(withPanel('room-2'), 'panel-1'))).toEqual(['Heat by radiation'])
  })

  it('have the temperature that a chilled beam cools the room to', () => {
    const place = { position: { x_m: 1, y_m: 1, z_m: 3 }, rotation_deg: 0 }
    const beam = { id: 'beam-1', name: 'Beam', type: 'chilled-beam', room: 'room-1', ...place }
    const range = { unit: '°C', min: 15, max: 40 }
    const now = building({ 'room-unit-1/cooling-setpoint': { commanded: 23 } }, [], {
      equipment: [...model.equipment, beam],
      points: [
        ...model.points,
        { id: 'room-unit-1/cooling-setpoint', kind: 'setpoint', writable: true, range },
        { id: 'room-unit-1/cooling-valve', kind: 'status', writable: false },
      ],
    })
    const controls = equipmentControls(now, 'beam-1')
    expect(names(controls)).toEqual(['Room cooled to'])
    const cooled = control(controls, 'slider', 'Room cooled to')
    expect([cooled.value, cooled.min, cooled.max]).toEqual([23, 15, 40])
    const point = 'room-unit-1/cooling-setpoint'
    expect(cooled.command(24)).toEqual({ type: 'write', point, value: 24 })
  })

  it('have the load of the servers, up to what they are made for', () => {
    const place = { position: { x_m: 1, y_m: 1, z_m: 0 }, rotation_deg: 0 }
    const sizes = { power: { value: 12, unit: 'kW' } }
    const rack = { id: 'rack-1', name: 'Servers', type: 'server-rack', ...place, sizes }
    const range = { unit: 'kW', min: 0, max: 40 }
    const now = building({ 'rack-1/load': { commanded: 6 } }, [], {
      equipment: [...model.equipment, { ...rack, room: 'room-1' }],
      points: [...model.points, { id: 'rack-1/load', kind: 'setpoint', writable: true, range }],
    })
    const controls = equipmentControls(now, 'rack-1')
    // Not the size, which is that of a heater with a thermostat.
    expect(names(controls)).toEqual(['Load'])
    const load = control(controls, 'slider', 'Load')
    expect([load.value, load.min, load.max]).toEqual([6, 0, 12])
    expect(load.command(8)).toEqual({ type: 'write', point: 'rack-1/load', value: 8 })
    expect(load.hint?.(8).text).toContain('warms its room more')
  })

  it('put both fans in Hand at the speed that they have', () => {
    const auto = { commanded: 64.4, true_value: 64, measured: 64 }
    const now = building({ 'ahu-1/supply-fan': auto, 'ahu-1/extract-fan': auto })
    const controls = equipmentControls(now, 'ahu-1')
    expect(names(controls)).not.toContain('Fan speed')
    const mode = control(controls, 'hand', 'Fan control')
    expect(mode.isHand).toBe(false)
    expect(mode.command(true)).toEqual({ type: 'set-hand-all', points: FANS, value: 64 })
  })

  it('have the fan speed in Hand only', () => {
    const controls = equipmentControls(building(fansInHand(30)), 'ahu-1')
    expect(control(controls, 'hand', 'Fan control').command(false)).toEqual({
      type: 'set-auto-all',
      points: FANS,
    })
    const speed = control(controls, 'slider', 'Fan speed')
    expect(speed.value).toBe(30)
    expect(speed.format(30)).toBe('30 %')
    expect(speed.command(45)).toEqual({ type: 'set-hand-all', points: FANS, value: 45 })
  })

  it('stay in Hand while the protection decides', () => {
    const held = { commanded: 0, true_value: 0, measured: 0, decider: 'protection' as const }
    const points = { 'ahu-1/supply-fan': held, 'ahu-1/extract-fan': held }
    const isHand = (activity: ActivityEntry[]) =>
      control(equipmentControls(building(points, activity), 'ahu-1'), 'hand', 'Fan control').isHand
    const byHand = FANS.map((point) => inHand(point, 100, 30))
    expect(isHand([])).toBe(false)
    expect(isHand(byHand)).toBe(true)
    expect(isHand([...byHand, ...byHand.map((it) => ({ ...it, change: 'auto' }) as never)])).toBe(
      false,
    )
  })

  it('resize both fans, in percent of what they were at the start', () => {
    const size = control(equipmentControls(building(), 'ahu-1'), 'slider', 'Fan size')
    expect([size.value, size.min, size.max]).toEqual([100, 50, 180])
    const larger = resized(1.4)
    expect(larger).toHaveLength(2)
    const newSizes = larger.flatMap((it): [string, number][] =>
      it.change === 'size' ? [[it.size, Number(Number(it.new).toPrecision(8))]] : [],
    )
    expect(size.command(140)).toEqual({
      type: 'resize',
      equipment: 'ahu-1',
      sizes: Object.fromEntries(newSizes),
    })

    // After that, 100% is still what it was at the start.
    const equipment = model.equipment.map((it) => {
      if (it.id !== 'ahu-1') return it
      const sizes = { ...it.sizes }
      for (const entry of larger) {
        const old = entry.change === 'size' && sizes[entry.size]
        if (old) sizes[entry.size] = { ...old, value: entry.new }
      }
      return { ...it, sizes }
    })
    const now = equipmentControls(building({}, larger, { equipment }), 'ahu-1')
    const next = control(now, 'slider', 'Fan size')
    expect(next.value).toBe(140)
    expect(next.command(140)).toEqual(size.command(140))
  })

  it('stop the wheel by hand', () => {
    const point = 'ahu-1/wheel'
    const wheel = (points: Record<string, PointValues>, activity: ActivityEntry[] = []) =>
      control(
        equipmentControls(building(points, activity), 'ahu-1'),
        'switch',
        'Heat recovery wheel',
      )
    expect(wheel({}).isOn).toBe(true)
    expect(wheel({}).command(false)).toEqual({ type: 'set-hand-all', points: [point], value: 0 })
    const stopped = { commanded: 0, true_value: 0, measured: 0, decider: 'hand' as const }
    const off = wheel({ [point]: stopped }, [inHand(point, 100, 0)])
    expect(off.isOn).toBe(false)
    expect(off.command(true)).toEqual({ type: 'set-auto-all', points: [point] })
  })

  it('acknowledge the frost protection only when it has tripped', () => {
    const name = 'Acknowledge frost protection and restart'
    expect(names(equipmentControls(building(), 'ahu-1'))).not.toContain(name)
    const frost = building({ 'ahu-1/frost-alarm': { true_value: true, measured: true } })
    expect(control(equipmentControls(frost, 'ahu-1'), 'action', name).command(undefined)).toEqual({
      type: 'write',
      point: 'ahu-1/alarm-acknowledge',
      value: true,
    })
  })
})

describe('the controls of a room and the building', () => {
  it('have the setpoint, the main switches and the weather', () => {
    const now = building()
    const setpoint = control(roomControls(now, 'room-1'), 'slider', 'Setpoint')
    expect(setpoint.command(19)).toEqual({
      type: 'write',
      point: 'room-unit-1/setpoint',
      value: 19,
    })
    expect(names(buildingSwitches(now))).toEqual(['Heating water', 'Air handling unit'])
    const outdoor = control(conditions(now), 'slider', 'Outdoor temperature')
    expect(outdoor).toMatchObject({ value: -10, min: -25, max: 30 })
    expect(outdoor.command(-20)).toEqual({
      type: 'change-physically',
      point: 'outdoor/temperature',
      value: -20,
    })
  })

  it('have the people in a room, up to one for each 2 m²', () => {
    const point = 'room-1/people'
    const people = (value: number, room = {}) => {
      const rooms = model.rooms.map((it) => ({ ...it, ...room }))
      const now = building({ [point]: { true_value: value } }, [], { rooms })
      return control(roomControls(now, 'room-1'), 'slider', 'People')
    }
    expect(people(0)).toMatchObject({ value: 0, min: 0, max: 50, step: 1 })
    expect(people(80).max).toBe(80)
    expect([0, 1, 7].map(people(0).format)).toEqual(['0 people', '1 person', '7 people'])
    expect(people(0).command(7)).toEqual({ type: 'change-physically', point, value: 7 })
    expect(people(0).hint?.(7).text).toMatch(/^More people .* rise in the room\.$/)
    expect(people(7).hint?.(0).text).toMatch(/^Fewer people .* fall in the room\.$/)
    const hours = { in_use: { weekday: { from: '07:00', to: '19:00' } } }
    expect(people(0, hours).hint?.(7).text).toContain('only in the hours')
  })

  it('make room for weather that was set elsewhere', () => {
    const cold = weather({ by_hand: -31.5 }, -31.5)
    const outdoor = control(conditions(cold), 'slider', 'Outdoor temperature')
    expect(outdoor).toMatchObject({ value: -31.5, min: -32 })
  })
})

/** The building with other weather. */
function weather(changes: Partial<WeatherNow>, temperature: number): Building {
  const now = building({ 'outdoor/temperature': { true_value: temperature } })
  return { ...now, weather: { ...now.weather, ...changes } }
}

describe('the weather', () => {
  const real = { year: 'stockholm-2019', from: '2019-07-22', since: '2026-01-12' }
  const time = '2019-07-23T07:30:12'
  const choice = (now: Building) => control(conditions(now), 'hand', 'Weather')

  it('is set by hand until the user chooses real weather', () => {
    const now = building()
    expect(names(conditions(now))).toEqual(['Weather', 'Outdoor temperature'])
    expect(choice(now)).toMatchObject({ isHand: true, choices: ['Real weather', 'By hand'] })
    // Without a day, the core takes that of today.
    expect(choice(now).command(false)).toEqual({ type: 'use-weather', year: 'stockholm-2019' })
    expect(weatherCredit(now)).toBe('')
  })

  it('has a start date and says who it is from when it is real', () => {
    const now = weather({ real, by_hand: null, time }, 17.26)
    expect(names(conditions(now))).toEqual(['Weather', 'Start date', 'Outdoor temperature'])
    expect(choice(now).isHand).toBe(false)
    const day = control(conditions(now), 'day', 'Start date')
    expect(day).toMatchObject({
      value: '2019-07-22',
      first: '2019-01-01',
      last: '2019-12-31',
      note: 'Stockholm, now 23 Jul 2019',
    })
    const from = '2019-01-21'
    expect(day.command(from)).toEqual({ type: 'use-weather', year: 'stockholm-2019', from })
    const credit = /SMHI, CC BY 4\.0.*Changed: .*STRÅNG data used here/
    expect(weatherCredit(now)).toMatch(credit)
    // By hand, it stays as warm as it is.
    const stay = { type: 'change-physically', point: 'outdoor/temperature', value: 17.3 }
    expect(choice(now).command(true)).toEqual(stay)
  })

  it('shows what was set by hand while the temperature is on its way there', () => {
    const now = weather({ real, by_hand: -5, time }, 12.4)
    expect(control(conditions(now), 'slider', 'Outdoor temperature').value).toBe(-5)
    expect(choice(now).isHand).toBe(true)
    expect(choice(now).command(false)).toEqual({ type: 'follow-weather' })
    const day = control(conditions(now), 'day', 'Start date')
    expect(day.hint?.('2019-01-21').text).toContain('stays where you set it')
    expect(weatherCredit(now)).not.toBe('')
  })

  it('is in the activity list in words', () => {
    const entry = { time: '2026-01-12T07:30:12', who: 'You' }
    const point = 'outdoor/temperature'
    const activity: ActivityEntry[] = [
      { ...entry, change: 'weather', old: null, new: real },
      { ...entry, change: 'hand', point, old: 17.26, new: -5 },
      { ...entry, change: 'auto', point, old: -5, new: 18 },
    ]
    expect(lastChanges(building({}, activity), 3).map((it) => `${it.what}: ${it.change}`)).toEqual([
      'Outdoor temperature: −5.0 °C → 18.0 °C, real weather again',
      'Outdoor temperature: 17.3 °C → −5.0 °C, by hand',
      'Weather: By hand → Stockholm from 22 Jul 2019',
    ])
  })
})

describe('the activity list', () => {
  const fansTo = (old: number, now: number) => FANS.map((point) => inHand(point, old, now))

  it('has one entry for a change of both fans', () => {
    const activity = [...resized(1.4), ...fansTo(100, 30), ...resized(1, 1.4, true)]
    expect(lastChanges(building({}, activity), 7)).toEqual([
      { time: '07:30', who: 'You', what: 'AHU-1 fan size', change: '140 % → 100 %, undo' },
      { time: '07:30', who: 'You', what: 'AHU-1 fan speed', change: '100 % → 30 %, in Hand' },
      { time: '07:30', who: 'You', what: 'AHU-1 fan size', change: '100 % → 140 %' },
    ])
  })

  it('calls a room by its name', () => {
    const change: ActivityEntry = {
      time,
      who: 'You',
      change: 'physical',
      point: 'room-1/people',
      old: 0,
      new: 7,
    }
    const [shown] = lastChanges(building({}, [change]), 7)
    expect(shown?.what).toBe('Open office people')
  })

  it('keeps changes apart that differ, or that others made', () => {
    const [supply, extract] = FANS
    const apart = [inHand(supply, 100, 30), inHand(extract, 100, 40)]
    expect(lastChanges(building({}, apart), 7).map(({ what }) => what)).toEqual([
      'AHU-1 extract fan',
      'AHU-1 supply fan',
    ])
    const others = [inHand(supply, 100, 30), { ...inHand(extract, 100, 30), who: 'BMS' }]
    expect(lastChanges(building({}, others), 7)).toHaveLength(2)
  })

  it('says only what is new', () => {
    const activity = [...fansTo(100, 30), ...fansTo(30, 50)]
    const [change, ...others] = changesFrom(building({}, activity), 2)
    expect(others).toEqual([])
    expect(change?.values).toBe('30 % → 50 %, in Hand')
  })
})

describe('what a control shows', () => {
  const [before, after] = [building(), building()]

  it('is what was asked until the building has it', async () => {
    const asked = new Asked<boolean>()
    let accept: (outcome: Outcome) => void = () => undefined
    const answer = new Promise<Outcome>((resolve) => (accept = resolve))
    const done = asked.ask(false, answer, () => before)
    expect(asked.shown(true, before)).toBe(false)
    accept({ accepted: true })
    await done
    expect(asked.shown(true, before)).toBe(false)
    expect(asked.shown(true, after)).toBe(true)
  })

  it('goes back when it was refused', async () => {
    const asked = new Asked<number>()
    const refused: Outcome = { accepted: false, reason: 'no' }
    expect(await asked.ask(99, Promise.resolve(refused), () => before)).toBe(refused)
    expect(asked.shown(24, before)).toBe(24)
  })

  it('is the last of two that were asked', async () => {
    const asked = new Asked<number>()
    const one = asked.ask(1, Promise.resolve({ accepted: false, reason: 'no' }), () => before)
    const two = asked.ask(2, new Promise(() => undefined), () => before)
    await one
    void two
    expect(asked.shown(24, after)).toBe(2)
  })
})

describe('a change', () => {
  const setup = () => {
    const store = new Store()
    store.receive(model, 0)
    store.receive(first, 0)
    const sent: ClientMessage[] = []
    store.commands.connected((message) => sent.push(message))
    const said: { text: string; action?: { name: string; run: () => void } | undefined }[] = []
    const view = new View()
    const changes = new Changes(store, view, (text, action) => said.push({ text, action }))
    const answer = (message: { accepted: true } | { accepted: false; reason: string }) => {
      const id = sent.at(-1)?.id ?? 0
      if (message.accepted) store.receive({ type: 'accepted', id }, 0)
      else store.receive({ type: 'refused', id, reason: message.reason }, 0)
    }
    return { store, view, changes, sent, said, answer }
  }
  const command: Command = { type: 'write', point: 'ahu-1/auto', value: false }

  it('says what to look for, and shows it sooner', async () => {
    const { view, changes, sent, said, answer } = setup()
    const made = changes.make(command, {
      text: 'The rooms cool.',
      watch: { speed: 600, system: 'temp' },
    })
    answer({ accepted: true })
    await made
    expect(said[0]).toMatchObject({ text: 'The rooms cool.', action: { name: 'Watch at 600×' } })
    said[0]?.action?.run()
    expect(view.system).toBe('temp')
    expect(sent.at(-1)?.command).toEqual({ type: 'set-mode', mode: { type: 'fast', speed: 600 } })
  })

  it('says why it was refused', async () => {
    const { changes, said, answer } = setup()
    const made = changes.make(command, { text: 'Never said' })
    answer({ accepted: false, reason: 'it is out of range' })
    await made
    const undone = changes.undo()
    answer({ accepted: false, reason: 'there is nothing to undo' })
    await undone
    expect(said.map(({ text }) => text)).toEqual([
      'Nothing was changed: it is out of range.',
      'Nothing was undone: there is nothing to undo.',
    ])
  })

  it('says what was undone, whatever else happened', async () => {
    const { store, changes, said, answer } = setup()
    const undone = changes.undo()
    answer({ accepted: true })
    await undone
    const other: ActivityEntry = {
      time,
      who: 'BMS',
      change: 'write',
      point: 'ahu-1/auto',
      old: true,
      new: false,
    }
    store.receive({ ...first, activity: [...resized(1.4), ...resized(1, 1.4, true), other] }, 50)
    store.receive({ ...first, activity: [] }, 100)
    expect(said.map(({ text }) => text)).toEqual(['Undone: AHU-1 fan size, 140 % → 100 %'])
  })
})

describe('the BMS', () => {
  const address = '127.0.0.1:50354'
  const write = (who: string): ActivityEntry => ({
    time,
    who,
    change: 'write',
    point: 'ahu-1/auto',
    old: true,
    new: false,
  })
  const who = (store: Store) => store.building?.activity.map((it) => it.who)

  it('has its name in the activity list, whichever of the two programs is first to tell', () => {
    const store = new Store()
    store.receive(model, 0)
    store.receive({ ...first, activity: [write(address), write('127.0.0.1:50355')] }, 0)
    expect(who(store)).toEqual([address, '127.0.0.1:50355'])
    let told = 0
    store.subscribe(() => told++)
    store.knowBms(new Set([address]))
    store.knowBms(new Set([address]))
    expect(told).toBe(1)
    store.receive({ ...first, activity: [write(address), write('You')] }, 50)
    expect(who(store)).toEqual(['BMS', '127.0.0.1:50355', 'BMS', 'You'])
  })
})

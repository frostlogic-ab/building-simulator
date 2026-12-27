import { MeshStandardNodeMaterial } from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import { Installation } from '../../src/renderer/equipment/installation'
import type { Readings } from '../../src/renderer/equipment/model'
import { litresIn, tapWaterOf } from '../../src/renderer/equipment/tap-water'
import { cssColour, cssGradient } from '../../src/renderer/flows/scales'
import { flowOf, lookOf, streamsOf } from '../../src/renderer/flows/streams'
import type { Materials } from '../../src/renderer/scene/materials'
import { type Building, firstMoment, type StateMessage } from '../../src/renderer/state/building'
import { buildingSwitches, equipmentControls } from '../../src/renderer/ui/details/controls'
import { howItWorks } from '../../src/renderer/ui/details/how'
import { statusOf } from '../../src/renderer/ui/details/status'
import { Trends } from '../../src/renderer/ui/details/trends'
import { useByHour, waterCounterOf } from '../../src/renderer/ui/details/water-use'
import { tagsOf } from '../../src/renderer/ui/labels'
import { equipmentIn, systemsOf } from '../../src/renderer/ui/systems'
import type { Model, PointValues } from '../../src/shared/api'
// What the core calculated for the office. record-water.ts says how to record it again.
import recording from '../fixtures/office-water.jsonl?raw'

type Moment = 'night' | 'day' | 'open' | 'hotOnly' | 'coldOnly' | 'shut'

const recorded = Object.assign(
  {},
  ...recording
    .trimEnd()
    .split('\n')
    .map((line) => JSON.parse(line) as object),
) as Record<Moment, StateMessage> & { model: Model }

const { model } = recorded
const stateAt = (moment: Moment) => recorded[moment]
const at = (moment: Moment, points: Record<string, PointValues> = {}): Building => {
  const state = stateAt(moment)
  return firstMoment(model, { ...state, points: { ...state.points, ...points } })
}

const STATION = 'hot-water-station-1'
const STREET = 'water-main-1/main/water'
/** How much came from the street in the recording, as the app writes it. */
const litresAt = (moment: Moment) =>
  `${((recorded[moment].flows?.[STREET]?.flow ?? 0) * 60).toFixed(1)} l/min`
const SUPPLY = `${STATION}/supply-valve`

/** Stands in for the library, which needs a browser to load its images. */
const shared = new MeshStandardNodeMaterial()
const materials = new Proxy({} as Materials, { get: () => shared })

function built(of: Model = model): Installation {
  const installation = new Installation(materials)
  installation.build(of)
  return installation
}

const readingsOf = ({ points, flows }: Building): Readings => ({
  number: (point) => {
    const value = points.get(point)?.true_value
    return typeof value === 'number' ? value : undefined
  },
  isOn: (point) => points.get(point)?.true_value === true,
  flow: (way) => litresIn(flows, [way]),
})

/** One for all, because it takes a while to build. */
const office = built()

/** How far the wheel of the meter turns in so many seconds, in radians. */
function turnedIn(moment: Moment, seconds: number): number {
  office.turnBack()
  office.update(readingsOf(at(moment)), seconds)
  const wheel = office.get(STATION)?.object.getObjectByName('meter-wheel')
  if (!wheel) throw new Error('There is no wheel')
  return Math.abs(wheel.rotation.z)
}

const flowAt = (moment: Moment) => at(moment).flows.get(`${STATION}/water-meter/water`)?.flow ?? 0
const told = (moment: Moment, id: string) => {
  office.update(readingsOf(at(moment)), 0.1)
  return office.get(id)?.describe()
}

describe('the water meter', () => {
  it('has a wheel that turns by the calculated flow', () => {
    // Ten radians for each litre
    for (const moment of ['day', 'open'] as const) {
      expect(flowAt(moment)).toBeGreaterThan(0.1)
      expect(turnedIn(moment, 0.05)).toBeCloseTo(flowAt(moment) * 10 * 0.05)
    }
    expect(turnedIn('open', 0.05) / turnedIn('day', 0.05)).toBeCloseTo(
      flowAt('open') / flowAt('day'),
    )
    expect(told('open', STATION)).toContain('water meter turning')
  })

  it('never seems to turn backwards, not even with every tap of the office open', () => {
    // From one picture to the next, it turns less than half of the way to its next vane.
    const toNextVane = (2 * Math.PI) / 7
    const everyTap = { ...stateAt('open').flows }
    everyTap[`${STATION}/water-meter/water`] = { flow: 1.1, start: 8, end: 8 }
    const installation = built()
    const readings = readingsOf(firstMoment(model, { ...stateAt('open'), flows: everyTap }))
    installation.update(readings, 1 / 60)
    const wheel = installation.get(STATION)?.object.getObjectByName('meter-wheel')
    expect(wheel?.rotation.z).toBeLessThan(0)
    expect(Math.abs(wheel?.rotation.z ?? 0)).toBeLessThan(toNextVane / 2)
  })

  it('stands still at night, when nothing is used', () => {
    const night = at('night')
    expect(night.time).toContain('T00:')
    // The circulation goes on, and does not pass the meter.
    expect(night.flows.get(`${STATION}/pump/water`)?.flow).toBeGreaterThan(0.05)
    expect(turnedIn('night', 10)).toBe(0)
    expect(told('night', STATION)).toMatch(/water meter standing still, pump turning/)
  })

  it('stands still when the supply is shut, with all taps open', () => {
    expect(turnedIn('shut', 10)).toBe(0)
  })

  it('does not move while time stands still', () => {
    expect(turnedIn('open', 0)).toBe(0)
  })
})

describe('the taps', () => {
  it('run while they are used', () => {
    expect(told('open', 'taps-1')).toMatch(
      /: kitchen running, basin running at 2 of 2, toilet running at 2 of 2$/,
    )
    // Somebody has flushed one of the two toilets.
    expect(told('day', 'taps-1')).toMatch(
      /: kitchen not running, basin not running, toilet running at 1 of 2$/,
    )
    for (const moment of ['night', 'shut'] as const) {
      expect(told(moment, 'taps-2')).toMatch(
        /: kitchen not running, basin not running, toilet not running$/,
      )
    }
  })

  it('run at as many as are open, also with only one of their waters', () => {
    // The toilets have no hot water, so nothing fills them when the cold valve is shut.
    expect(told('hotOnly', 'taps-1')).toMatch(
      /: kitchen running, basin running at 2 of 2, toilet not running$/,
    )
    expect(told('coldOnly', 'taps-1')).toMatch(
      /: kitchen running, basin running at 2 of 2, toilet running at 2 of 2$/,
    )
  })

  it('run at one of two when one person washes their hands', () => {
    // Nobody holds them open, and only one lets water through.
    for (const moment of ['open', 'hotOnly', 'coldOnly'] as const) {
      const state = stateAt(moment)
      const flows = Object.fromEntries(
        Object.entries(state.flows ?? {}).map(([id, it]) => [id, { ...it, flow: it.flow / 2 }]),
      )
      const points = { ...state.points, 'taps-1/basin': { true_value: false } }
      const installation = built()
      installation.update(readingsOf(firstMoment(model, { ...state, points, flows })), 0.1)
      expect(installation.get('taps-1')?.describe(), moment).toContain('basin running at 1 of 2')
    }
  })

  it('are drawn only where the building has them', () => {
    const without: Model = {
      ...model,
      equipment: model.equipment.map((it) =>
        it.id === 'taps-1' && it.sizes?.['kitchen-taps']
          ? {
              ...it,
              sizes: { ...it.sizes, 'kitchen-taps': { ...it.sizes['kitchen-taps'], value: 0 } },
            }
          : it,
      ),
    }
    expect(Object.keys(built().get('taps-1')?.ways ?? {})).toContain('kitchen/cold')
    const taps = built(without).get('taps-1')
    expect(Object.keys(taps?.ways ?? {})).toEqual(['basin/cold', 'basin/hot', 'toilet/cold'])
    expect(taps?.describe()).not.toContain('kitchen running')
  })

  it('have pipes that begin where the pipes of the building end', () => {
    const { ways, ports } = built().get('taps-1') ?? {}
    for (const [id, way] of Object.entries(ways ?? {})) {
      const port = ports?.[id.endsWith('hot') ? 'hot-water' : 'cold-water']?.at ?? [0, 0, 0]
      const [start = [0, 0, 0]] = way.route
      expect(Math.hypot(...start.map((it, i) => it - (port[i] ?? 0))), id).toBeLessThan(0.08)
    }
  })
})

describe('the water in 3D', () => {
  const installation = built()
  const drawn = streamsOf(
    installation.connections?.ways ?? new Map(),
    installation.waysThroughParts,
    model.rooms,
  )

  it('has a stream for every flow of tap water that the core calculates', () => {
    const { connections, parts } = tapWaterOf(model)
    const ofTaps = [...at('open').flows.keys()].filter(
      (id) => connections.has(id) || parts.has(id.slice(0, id.lastIndexOf('/'))),
    )
    expect(ofTaps.length).toBeGreaterThan(20)
    expect(ofTaps.filter((id) => !drawn.some(({ flow }) => flow === id))).toEqual([])
  })

  it('moves when it is used, and falls from the taps only then', () => {
    const falling = drawn.filter(({ flow, isFull }) => flow === 'taps-1/basin/cold' && !isFull)
    expect(falling).toHaveLength(1)
    for (const stream of drawn.filter(({ flow }) => /^taps-1|^water-main/.test(flow))) {
      const strengthAt = (moment: Moment) =>
        lookOf(stream, flowOf(stream, at(moment).flows)?.flow ?? 0).strength
      expect(strengthAt('open'), stream.flow).toBeGreaterThan(0)
      expect(strengthAt('night'), stream.flow).toBe(0)
      expect(strengthAt('shut'), stream.flow).toBe(0)
    }
  })

  it('falls from a tap as cold and hot together, or as the one that runs', () => {
    const [jet] = drawn.filter(({ flow, isFull }) => flow === 'taps-1/basin/cold' && !isFull)
    if (!jet) throw new Error('Nothing falls into the basin')
    const fallingAt = (moment: Moment) => {
      const { flows } = at(moment)
      const [cold, hot] = ['cold', 'hot'].map((it) => flows.get(`taps-1/basin/${it}`))
      const falls = flowOf(jet, flows)
      if (!cold || !hot || !falls) throw new Error('The recording has no basin')
      expect(lookOf(jet, falls.flow).strength).toBeGreaterThan(0)
      return { cold, hot, falls }
    }
    const both = fallingAt('open')
    expect(both.falls.flow).toBeCloseTo(both.cold.flow + both.hot.flow)
    // Six tenths of it is hot, or nearly.
    expect(both.falls.end).toBeGreaterThan(35)
    expect(both.falls.end).toBeLessThan(42)
    const hotOnly = fallingAt('hotOnly')
    expect(hotOnly.cold.flow).toBe(0)
    expect(hotOnly.falls.flow).toBeCloseTo(hotOnly.hot.flow)
    expect(hotOnly.falls.end).toBeCloseTo(hotOnly.hot.end)
    const coldOnly = fallingAt('coldOnly')
    expect(coldOnly.falls.end).toBeCloseTo(coldOnly.cold.end, 0)
  })

  it('comes in from the street', () => {
    const route = drawn.find(({ flow }) => flow === STREET)?.route ?? []
    // From outside of the building to the water room
    expect(route[0]?.[0]).toBeLessThan(0)
    expect(installation.get('water-main-1')?.describe()).toBe('Water main')
  })

  it('has no tank, because the core calculates none', () => {
    const names: string[] = []
    installation.get(STATION)?.object.traverse(({ name }) => names.push(name))
    expect(names.some((name) => name.startsWith('water-meter'))).toBe(true)
    expect(names.filter((name) => name.includes('tank'))).toEqual([])
  })
})

describe('the tap water of a building', () => {
  it('goes from the street to the taps and back', () => {
    const { equipment, connections, cold, fromStreet, supplyValves } = tapWaterOf(model)
    expect([...equipment]).toEqual(
      expect.arrayContaining(['water-main-1', STATION, 'taps-1', 'taps-2']),
    )
    expect([...equipment].filter((id) => id.startsWith('district'))).toEqual([])
    expect(connections.has('circulation-pipe')).toBe(true)
    expect(connections.has('hot-water-district-supply-pipe')).toBe(false)
    expect([...cold].toSorted()).toEqual([
      'cold-water-riser',
      'taps-1-cold-water-pipe',
      'taps-2-cold-water-pipe',
      'water-main-pipe',
    ])
    expect(fromStreet).toEqual([STREET])
    expect(supplyValves).toEqual([{ equipment: STATION, point: SUPPLY }])
  })

  it('is apart from the heating, and the station belongs to both', () => {
    const [water, heat] = (['water', 'heat'] as const).map((it) => equipmentIn(at('day'), it))
    expect(water).toEqual(expect.arrayContaining(['water-main-1', STATION, 'taps-1']))
    expect(heat).toContain(STATION)
    expect(heat?.filter((id) => /^taps|^water-main/.test(id))).toEqual([])
  })

  it('is nothing in a building without a water main', () => {
    const dry = { ...model, equipment: [], connections: [] }
    expect(tapWaterOf(dry).fromStreet).toEqual([])
    const names = systemsOf(firstMoment(dry, stateAt('day'))).map(({ id }) => id)
    expect(names).not.toContain('water')
  })
})

describe('the list of systems', () => {
  const water = (moment: Moment) => systemsOf(at(moment)).find(({ id }) => id === 'water')

  it('has how much comes in from the street', () => {
    expect(water('day')).toEqual({ id: 'water', name: 'Water', value: litresAt('day') })
    expect(water('night')?.value).toBe('0.0 l/min')
    expect(water('shut')?.value).toBe('0.0 l/min')
  })

  it('shows the colours of cold and hot tap water', () => {
    const gradient = cssGradient('water', { from: 5, to: 60 })
    expect(gradient).toContain(cssColour('water', 5))
    expect(gradient).toContain(cssColour('water', 60))
  })
})

describe('the tags', () => {
  const valueOf = (moment: Moment, id: string) =>
    tagsOf(at(moment), 'water', null, null).find((it) => it.id === id)?.value

  it('have what says most about each', () => {
    expect(valueOf('open', STATION)).toMatch(/^\d\d\.\d °C$/)
    expect(valueOf('open', 'water-main-1')).toBe(litresAt('open'))
    expect(valueOf('day', 'taps-1')).toBe(litresAt('day'))
    expect(valueOf('day', 'taps-2')).toBe('0.0 l/min')
  })
})

describe('the switch for the water supply', () => {
  const inBuilding = (moment: Moment) =>
    buildingSwitches(at(moment)).filter(({ name }) => name === 'Water supply')

  it('operates the valve in the core', () => {
    const [control, ...others] = inBuilding('open')
    expect(others).toEqual([])
    expect(control).toMatchObject({ isOn: true, note: `${litresAt('open')} being used` })
    expect(control?.command(false)).toEqual({
      type: 'change-physically',
      point: SUPPLY,
      value: false,
    })
    expect(control?.hint?.(false).text).toContain('Nothing comes from the street')
  })

  it('says when it is shut', () => {
    expect(inBuilding('shut')).toMatchObject([{ isOn: false, note: 'Valve shut' }])
    expect(statusOf(at('shut'), STATION)).toEqual({ light: 'warn', text: 'Water supply shut' })
  })

  it('is in the panel of the station too, and not in that of the heating', () => {
    const names = (id: string) => equipmentControls(at('day'), id).map(({ name }) => name)
    expect(names(STATION)).toContain('Water supply open')
    expect(names('water-main-1')).toEqual(['Water supply open'])
    expect(names('district-heating-1')).not.toContain('Hot water station')
  })
})

describe('the panel of the taps', () => {
  it('has a switch for each kind of tap', () => {
    const switches = equipmentControls(at('night'), 'taps-1')
      .filter(({ name }) => name.endsWith('held open'))
      .map(({ name, command }) => [name, (command as (on: boolean) => unknown)(true)])
    expect(switches.map(([name]) => name).toSorted()).toEqual([
      'Basin held open',
      'Kitchen held open',
      'Toilet held open',
    ])
    expect(switches[0]?.[1]).toMatchObject({ type: 'change-physically', value: true })
  })

  it('says whether someone uses them', () => {
    expect(statusOf(at('day'), 'taps-1').text).toBe('In use')
    expect(statusOf(at('day'), 'taps-2').text).toBe('Not in use')
  })
})

describe('how it works', () => {
  const step = (moment: Moment, equipment: string, id: string) =>
    howItWorks(at(moment), equipment).find((it) => it.id === id)

  it('tells of the tap water, and not of heating', () => {
    expect(step('day', STATION, 'water-meter')?.text).toContain('Counts every litre')
    expect(step('day', STATION, 'pump')?.text).toContain('no tap runs cold first')
    expect(step('day', STATION, 'heat-exchanger')?.text).toContain('bacteria')
    // The valve in the district heating has the usual text.
    expect(step('day', STATION, 'control-valve')?.text).toContain('heating water')
  })

  it('has the water that comes in and that leaves now', () => {
    const litres = (moment: Moment, equipment: string, id: string) =>
      step(moment, equipment, id)?.live.find(({ name }) => name === 'Water')?.value
    expect(litres('open', 'water-main-1', 'main')).toBe(litresAt('open'))
    expect(litres('day', 'taps-1', 'toilet')).toBe(litresAt('day'))
    expect(litres('night', 'taps-1', 'toilet')).toBe('0.0 l/min')
  })
})

describe('the use of water in a day', () => {
  const HOUR = 3600
  /** What the meter shows after each two minutes, when so many litres run in an hour. */
  const metered = (litresAt: (hour: number) => number, hours: number, from = 0) => {
    let m3 = from
    return Array.from({ length: hours * 30 + 1 }, (_, i) => {
      if (i > 0) m3 += litresAt(Math.floor((i - 1) / 30)) / 30 / 1000
      return { seconds: i * 120, value: m3 }
    })
  }

  it('is counted for each hour of the clock', () => {
    const hours = useByHour(
      metered((hour) => hour * 10, 4),
      6 * HOUR,
    )
    expect(hours.map(({ from }) => from / HOUR)).toEqual([6, 7, 8, 9])
    hours.forEach(({ litres }, i) => {
      expect(litres).toBeCloseTo(i * 10)
    })
  })

  it('shares what passed between two hours by the time in each', () => {
    const [first, second] = useByHour(
      [
        { seconds: 1800, value: 1 },
        { seconds: 1800 + HOUR, value: 1.1 },
      ],
      0,
    )
    expect(first?.litres).toBeCloseTo(50)
    expect(second?.litres).toBeCloseTo(50)
  })

  it('has 24 hours at most, with the newest one last', () => {
    const hours = useByHour(
      metered(() => 30, 30),
      0,
    )
    expect(hours.length).toBeLessThanOrEqual(24)
    expect(hours.at(-1)?.from).toBe(29 * HOUR)
  })

  it('goes on when the meter starts from 0 again', () => {
    const [hour] = useByHour(
      [
        { seconds: 0, value: 299.99 },
        { seconds: 120, value: 0.01 },
      ],
      0,
    )
    expect(hour?.litres).toBeCloseTo(10)
  })

  it('comes from the volume that the station reports', () => {
    const line = waterCounterOf(at('day'), STATION)
    expect(line).toMatchObject({ point: `${STATION}/volume`, version: 'measured' })
    for (const other of ['taps-1', 'district-heating-substation-1']) {
      expect(waterCounterOf(at('day'), other)).toBeUndefined()
    }
    const trends = new Trends()
    trends.add(at('night'))
    trends.add(at('day'))
    expect(line && trends.samplesOf(line)).toHaveLength(2)
  })
})

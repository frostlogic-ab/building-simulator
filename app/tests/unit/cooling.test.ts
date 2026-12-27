import { Color, type InstancedMesh, Matrix4, MeshStandardNodeMaterial, Vector3 } from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import { isBufferTank } from '../../src/renderer/equipment/buffer-tank'
import { isChiller } from '../../src/renderer/equipment/chiller'
import { isColdRoomEvaporator } from '../../src/renderer/equipment/cold-room-evaporator'
import { coolingOf, coolingPower } from '../../src/renderer/equipment/cooling'
import { Installation } from '../../src/renderer/equipment/installation'
import type { Readings } from '../../src/renderer/equipment/model'
import { lookOfFrost } from '../../src/renderer/equipment/parts/evaporator'
import {
  colourAt,
  colourOfRefrigerant,
  lookOfRefrigerant,
  placeAt,
  REFRIGERANT,
  refrigerantIn,
  stateOf,
} from '../../src/renderer/flows/refrigerant'
import { lookOfSinking, streamsOf } from '../../src/renderer/flows/streams'
import { isRefrigerationPlant } from '../../src/renderer/equipment/refrigeration-plant'
import { isRoomCooler } from '../../src/renderer/equipment/room-cooler'
import { isDryCooler, TYPES } from '../../src/renderer/equipment/type'
import type { Materials } from '../../src/renderer/scene/materials'
import {
  type Building,
  firstMoment,
  nextMoment,
  type StateMessage,
} from '../../src/renderer/state/building'
import { equipmentInWords } from '../../src/renderer/ui/details/equipment'
import { howItWorks } from '../../src/renderer/ui/details/how'
import { equipmentIn, systemsOf } from '../../src/renderer/ui/systems'
import type { Model, RefrigerantPlace } from '../../src/shared/api'
// What the core calculated for the office. record-cooling.ts says how to record it again.
import recording from '../fixtures/office-cooling.jsonl?raw'

type Moment = 'running' | 'defrosting' | 'stopped'

const recorded = Object.assign(
  {},
  ...recording
    .trimEnd()
    .split('\n')
    .map((line) => JSON.parse(line) as object),
) as Record<Moment, StateMessage> & { model: Model }
const { model } = recorded
const at = (moment: Moment): Building => firstMoment(model, recorded[moment])

/** Stands in for the library, which needs a browser to load its images. */
const shared = new MeshStandardNodeMaterial()
const materials = new Proxy({} as Materials, { get: () => shared })
const installation = new Installation(materials)
installation.build(model)

const readingsOf = ({ points, frost }: Building): Readings => ({
  number: (point) => {
    const value = points.get(point)?.true_value
    return typeof value === 'number' ? value : undefined
  },
  isOn: (point) => points.get(point)?.true_value === true,
  frost: (part) => frost?.[part],
})

const hex = (colour: Color) => `#${colour.getHexString()}`
const passing = (moment: Moment, flow: string) => {
  const found = refrigerantIn(at(moment)).get(flow)
  if (!found) throw new Error(`No refrigerant passes ${flow}`)
  return found
}
const CHILLER = 'chiller-1'
const COIL = 'evaporator-2/coil'
const inChiller = (part: string) => `${CHILLER}/${part}/refrigerant`

describe('the state of the refrigerant', () => {
  const seen = (phase: RefrigerantPlace['phase'], temperature: number, gas_share: number) => ({
    phase,
    temperature,
    gas_share,
  })

  it('has the four names and colours of the design', () => {
    expect(Object.values(REFRIGERANT).map(({ name, colour }) => [name, hex(colour)])).toEqual([
      ['Hot gas', '#ff5136'],
      ['Liquid', '#ffc247'],
      ['Mixture', '#58d2ff'],
      ['Cold gas', '#6f86ff'],
    ])
  })

  it.each([
    ['hot-gas', seen('gas', 60, 1)],
    ['cold-gas', seen('gas', 5, 1)],
    ['liquid', seen('liquid', 30, 0)],
    ['mixture', seen('mixture', -5, 0.3)],
    // A receiver has a little gas above its liquid.
    ['liquid', seen('mixture', 27, 0.04)],
    ['hot-gas', seen('mixture', 45, 0.999)],
    ['hot-gas', seen('supercritical', 90, 1)],
    ['liquid', seen('supercritical', 20, 0)],
  ] as const)('is %s for what the core has calculated', (state, place) => {
    expect(stateOf(place)).toBe(state)
    expect(hex(colourOfRefrigerant(place))).toBe(hex(REFRIGERANT[state].colour))
  })

  it('changes its colour without a jump', () => {
    const redOf = (celsius: number) => colourOfRefrigerant(seen('gas', celsius, 1)).r
    const reds = Array.from({ length: 31 }, (_, i) => redOf(20 + i))
    for (const [i, red] of reds.slice(1).entries()) {
      expect(red - (reds[i] ?? 0)).toBeGreaterThanOrEqual(0)
      expect(red - (reds[i] ?? 0)).toBeLessThan(0.15)
    }
  })
})

describe('the circuit of the running chiller', () => {
  it('has the state that the core has calculated in each place', () => {
    const circuits = recorded.running.refrigerant_circuits ?? []
    const places = circuits.flatMap((it) => it.places)
    const between = (place: string) => {
      const found = places.find(({ at }) => {
        return at.type === 'between' && at.equipment === CHILLER && at.place === place
      })
      if (!found) throw new Error(`There is no place ${place}`)
      return found
    }
    for (const [part, from, to] of [
      ['compressor', 'suction-gas', 'hot-gas'],
      ['condenser', 'hot-gas', 'condensed'],
      ['receiver', 'condensed', 'liquid'],
      ['expansion-valve', 'liquid', 'after-expansion-valve'],
      ['evaporator', 'after-expansion-valve', 'suction-gas'],
    ] as const) {
      const it = passing('running', inChiller(part))
      expect(placeAt(it, 0), part).toBe(between(from))
      expect(placeAt(it, 1), part).toBe(between(to))
      for (const [share, place] of [
        [0, between(from)],
        [1, between(to)],
      ] as const) {
        expect(hex(colourAt(it, share, new Color()))).toBe(hex(colourOfRefrigerant(place)))
      }
    }
  })

  it('is hot gas, liquid, mixture and cold gas on its way round', () => {
    const after = (part: string) => stateOf(placeAt(passing('running', inChiller(part)), 1))
    expect(after('compressor')).toBe('hot-gas')
    expect(after('receiver')).toBe('liquid')
    expect(after('expansion-valve')).toBe('mixture')
    expect(after('evaporator')).toBe('cold-gas')
  })

  it('follows the sections of an exchanger from one end to the other', () => {
    const { places } = passing('running', inChiller('condenser'))
    expect(places.length).toBeGreaterThan(8)
    expect(places.map(({ share }) => share)).toEqual(places.map(({ share }) => share).sort())
    // It only gives off heat there.
    const heats = places.map(({ place }) => place.enthalpy)
    expect(heats.at(0)).toBeGreaterThan(heats.at(-1) ?? Infinity)
  })

  it('has a stream for every part and pipe that refrigerant passes', () => {
    const { connections, waysThroughParts } = installation
    if (!connections) throw new Error('Nothing was built')
    const streams = streamsOf(connections.ways, waysThroughParts, model.rooms)
    const drawn = new Set(
      streams.filter(({ medium }) => medium === 'refrigerant').map(({ flow }) => flow),
    )
    expect([...drawn].sort()).toEqual([...refrigerantIn(at('running')).keys()].sort())
  })

  it('stands still when the chiller has stopped, and only then', () => {
    for (const part of ['compressor', 'condenser', 'expansion-valve']) {
      expect(lookOfRefrigerant(passing('running', inChiller(part)).flow).speed).toBeGreaterThan(0)
    }
    expect(lookOfRefrigerant(passing('stopped', inChiller('compressor')).flow)).toEqual({
      speed: 0,
      strength: 0,
    })
  })

  it('moves faster with more refrigerant, and backwards when that goes back', () => {
    const [little, much] = [lookOfRefrigerant(5), lookOfRefrigerant(50)]
    expect(much.speed).toBeGreaterThan(little.speed)
    expect(much.strength).toBeGreaterThan(little.strength)
    expect(lookOfRefrigerant(-5)).toEqual({ ...little, speed: -little.speed })
  })
})

describe('the frost', () => {
  const frostIn = (moment: Moment) => at(moment).frost?.[COIL] ?? { mass: NaN, filled: NaN }

  /** The thickness and the height of the frost on each fin, as it is drawn. */
  function drawn(moment: Moment | { mass: number; filled: number }) {
    const building = typeof moment === 'string' ? at(moment) : at('running')
    const now = typeof moment === 'string' ? building : { ...building, frost: { [COIL]: moment } }
    const unit = installation.get('evaporator-2')
    unit?.update(readingsOf(now), 0)
    const frost = unit?.object.getObjectByName('frost') as InstancedMesh | undefined
    if (!frost) throw new Error('The evaporator has no frost')
    const sizes = Array.from({ length: frost.count }, (_, i) => {
      const place = new Matrix4()
      frost.getMatrixAt(i, place)
      return new Vector3().setFromMatrixScale(place)
    })
    const mean = (axis: 'x' | 'y') => sizes.reduce((sum, it) => sum + it[axis], 0) / sizes.length
    return { isSeen: frost.visible, thickness: mean('x'), height: mean('y') }
  }

  it('is as thick as the calculated mass makes it', () => {
    const { mass, filled } = frostIn('running')
    expect(mass).toBeGreaterThan(0.01)
    const times = (n: number) => drawn({ mass: mass * n, filled: filled * n })
    const [one, two, four] = [times(1), times(2), times(4)]
    expect(one.isSeen).toBe(true)
    expect(two.thickness).toBeGreaterThan(one.thickness)
    expect(four.thickness).toBeGreaterThan(two.thickness)
    expect(two.height).toBeGreaterThan(one.height)
    // The root of it, so that a thin layer is seen
    expect(lookOfFrost(4 * filled).thickness).toBeCloseTo(2 * lookOfFrost(filled).thickness, 10)
  })

  it('melts during a defrost, as the core has calculated it', () => {
    expect(frostIn('defrosting').mass).toBeLessThan(frostIn('running').mass / 2)
    const before = drawn('running')
    expect(drawn('defrosting').thickness).toBeLessThan(before.thickness)
    expect(installation.get('evaporator-2')?.describe()).toContain('defrost heater glowing')
  })

  it('is gone when nothing of it is left', () => {
    expect(drawn({ mass: 0, filled: 0 }).isSeen).toBe(false)
    expect(lookOfFrost(0)).toEqual({ thickness: 0, reach: 0 })
  })

  it('leaves room for no air when it fills all of the gap', () => {
    expect(lookOfFrost(1).thickness).toBeGreaterThan(lookOfFrost(0.5).thickness)
    expect(lookOfFrost(2)).toEqual(lookOfFrost(1))
  })
})

describe('the news of the core', () => {
  it('leaves the refrigerant and the frost as they were when it does not tell of them', () => {
    const before = at('running')
    const { refrigerant_circuits: _circuits, frost: _frost, ...silent } = recorded.running
    const after = nextMoment(before, { ...silent, points: {}, activity: [] })
    expect(after.refrigerant_circuits).toBe(before.refrigerant_circuits)
    expect(after.frost).toBe(before.frost)
  })
})

describe('the Cooling view', () => {
  it('has all that cools, with its pipes, and what blows the heat away', () => {
    const { equipment, connections, outdoors, movesOwnAir } = coolingOf(model)
    expect([...equipment].sort()).toEqual(
      model.equipment
        .map(({ id }) => id)
        .filter((id) => id !== 'server-rack-1')
        .sort(),
    )
    expect(connections).toContain('evaporator-1-liquid-pipe')
    expect(connections).toContain('brine-supply-pipe')
    expect([...outdoors].sort()).toEqual(['dry-cooler-1', 'refrigeration-plant-1'])
    expect(movesOwnAir).toContain('evaporator-2')
    expect(movesOwnAir).not.toContain('chilled-beam-4')
  })

  it('is not a part of the heating or of the ventilation', () => {
    const building = at('running')
    expect(equipmentIn(building, 'cool')).toContain(CHILLER)
    for (const system of ['heat', 'air'] as const) {
      expect(equipmentIn(building, system)).not.toContain(CHILLER)
      expect(equipmentIn(building, system)).not.toContain('dry-cooler-1')
    }
  })

  it('says how much heat the evaporators take up', () => {
    const [running, stopped] = [at('running'), at('stopped')]
    const water = running.flows.get(`${CHILLER}/evaporator/water`)
    if (!water) throw new Error('No water passes the chiller')
    const kilowatts = water.flow * 4.186 * (water.start - water.end)
    expect(coolingPower(running, CHILLER)).toBeCloseTo(kilowatts, 6)
    expect(coolingPower(running)).toBeGreaterThan(kilowatts)
    expect(coolingPower(stopped, CHILLER)).toBeLessThan(1)
    expect(systemsOf(running).find(({ id }) => id === 'cool')?.value).toMatch(/^\d+\.\d kW$/)
  })

  it('lets cold air sink from a beam only while cold water passes it', () => {
    const cold = { flow: 0.1, start: 14, end: 17 }
    expect(lookOfSinking(cold, 24).speed).toBeGreaterThan(0)
    expect(lookOfSinking({ ...cold, flow: 0 }, 24).speed).toBe(0)
    expect(lookOfSinking({ ...cold, start: 24, end: 24 }, 24).speed).toBe(0)
  })
})

describe('the details of cooling equipment', () => {
  it('tell what each part does, with the state of the refrigerant', () => {
    const steps = howItWorks(at('running'), CHILLER)
    expect(steps.slice(0, 5).map(({ id }) => id)).toEqual([
      'compressor',
      'condenser',
      'receiver',
      'expansion-valve',
      'evaporator',
    ])
    for (const { text, id } of steps) expect(text, id).not.toBe('')
    const out = steps[0]?.live.find(({ name }) => name === 'Out')?.value
    expect(out).toMatch(/^Hot gas, \d+\.\d °C, \d+\.\d bar$/)
  })

  it('tell of the cooling and of the frost', () => {
    const facts = (equipment: string) =>
      Object.fromEntries(
        (equipmentInWords(at('running'), equipment)?.facts ?? []).map((it) => [it.name, it.value]),
      )
    expect(facts(CHILLER)['Cooling']).toMatch(/kW$/)
    expect(Number(facts(CHILLER)['Cooling for each kW'])).toBeGreaterThan(1)
    expect(facts('evaporator-2')['Frost']).toMatch(/^0\.\d\d kg$/)
  })

  it('have a text for each part of all equipment that cools', () => {
    for (const { id } of model.equipment) {
      for (const step of howItWorks(at('running'), id)) expect(step.text, step.id).not.toBe('')
    }
  })
})

describe('the types that cool', () => {
  it.each([
    ['chiller', isChiller],
    ['refrigeration-plant', isRefrigerationPlant],
    ['evaporator', isColdRoomEvaporator],
    ['dry-cooler', isDryCooler],
    ['room-cooler', isRoomCooler],
    ['buffer-tank', isBufferTank],
  ] as const)('look like a %s only when they are one', (id, isIt) => {
    const alike = Object.entries(TYPES).filter(([, type]) => type && isIt(type))
    expect(alike.map(([name]) => name)).toEqual([id])
  })
})

describe('the meshes of the equipment', () => {
  it('are few, and what moves keeps its own', () => {
    const unit = installation.get('evaporator-2')
    const meshes: string[] = []
    unit?.object.traverse((it) => {
      if ('isMesh' in it) meshes.push(it.name)
    })
    expect(meshes.filter((name) => name === 'aluminium' || name === 'copper')).toEqual([])
    const wheel = unit?.object.getObjectByName('fan-wheel')
    expect(wheel?.children.length).toBeGreaterThan(0)
    const before = wheel?.rotation.z ?? NaN
    unit?.update({ number: () => 100, isOn: () => true }, 0.05)
    expect(wheel?.rotation.z).toBeGreaterThan(before)
  })
})

import {
  Color,
  type Mesh,
  MeshStandardNodeMaterial,
  type Object3D,
  Raycaster,
  Vector3,
} from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import { type RoutedPipe, shareOf } from '../../src/renderer/building/routes'
import { carriedBy } from '../../src/renderer/equipment/connections'
import { Installation } from '../../src/renderer/equipment/installation'
import type { EquipmentModel, Readings } from '../../src/renderer/equipment/model'
import { isCo2Plant, isGasCooler, TYPES } from '../../src/renderer/equipment/type'
import { cyclesOf, stateAfter } from '../../src/renderer/flows/cycle'
import { LARGEST, texturesFor } from '../../src/renderer/flows/drawing'
import {
  colourAt,
  liquidLevels,
  lookOfRefrigerant,
  passingIn,
  placeAt,
  REFRIGERANT,
  refrigerantIn,
  stateOf,
} from '../../src/renderer/flows/refrigerant'
import {
  boilsAt,
  canPassCriticalPoint,
  liquidShareOf,
  saturationOf,
} from '../../src/renderer/flows/saturation'
import { streamsOf } from '../../src/renderer/flows/streams'
import { lengthOf, type Point } from '../../src/renderer/scene/geometry'
import { type Materials, paintOf } from '../../src/renderer/scene/materials'
import { type Building, firstMoment, type StateMessage } from '../../src/renderer/state/building'
import { equipmentControls } from '../../src/renderer/ui/details/controls'
import { equipmentInWords } from '../../src/renderer/ui/details/equipment'
import { howItWorks } from '../../src/renderer/ui/details/how'
import { statusOf } from '../../src/renderer/ui/details/status'
import { sensorLabels } from '../../src/renderer/ui/labels'
import { cornersOf, pictureOf } from '../../src/renderer/ui/ph-diagram'
import { systemsOf } from '../../src/renderer/ui/systems'
import type { Model, PointValues } from '../../src/shared/api'
// What the core calculated for the supermarket. record-co2-plant.ts says how to record it again.
import recording from '../fixtures/store-cooling.jsonl?raw'
import connectionsFile from '../../../templates/supermarket/connections.json'
import equipmentFile from '../../../templates/supermarket/equipment.json'
import roomsFile from '../../../templates/supermarket/rooms.json'

type Moment = 'mild' | 'hot' | 'stopped'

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

/** The whole store, as it is in `templates/supermarket/`. */
const store = {
  ...model,
  rooms: roomsFile.rooms,
  equipment: equipmentFile.equipment,
  connections: connectionsFile.connections,
} as unknown as Model
const whole = new Installation(materials)
whole.build(store)

const PLANT = 'cr-1'
const COOLER = 'gc-1'
const CHILLED = ['chilled-1', 'chilled-2', 'chilled-3', 'chilled-4']
const FROZEN = ['frozen-1', 'frozen-2', 'frozen-3']
const CRITICAL = saturationOf('R744')?.critical ?? { pressure: 0, enthalpy: 0 }

function get(id: string, from = installation): EquipmentModel {
  const found = from.get(id)
  if (!found) throw new Error(`There is no ${id}`)
  return found
}

const readingsOf = (building: Building): Readings => {
  const levels = liquidLevels(building)
  return {
    number: (point) => {
      const value = building.points.get(point)?.true_value
      return typeof value === 'number' ? value : undefined
    },
    isOn: (point) => building.points.get(point)?.true_value === true,
    level: (part) => levels.get(part),
  }
}

const named = (object: Object3D, name: string): Object3D => {
  const found = object.getObjectByName(name)
  if (!found) throw new Error(`There is no ${name}`)
  return found
}
const passing = (moment: Moment, flow: string) => {
  const found = refrigerantIn(at(moment)).get(flow)
  if (!found) throw new Error(`No refrigerant passes ${flow}`)
  return found
}
const hex = (colour: Color) => `#${colour.getHexString()}`

describe('the plant in 3D', () => {
  const plant = get(PLANT)

  it('is the only type that looks like one, and so is its cooler', () => {
    const alike = (isIt: typeof isGasCooler) =>
      Object.entries(TYPES).flatMap(([id, type]) => (type && isIt(type) ? [id] : []))
    expect(alike(isCo2Plant)).toEqual(['co2-plant'])
    expect(alike(isGasCooler)).toEqual(['gas-cooler'])
  })

  it('has four compressors for chilled and three for frozen goods, in two colours', () => {
    /** The paints on a compressor, which are merged into one mesh. */
    const paintsOf = (id: string): Set<number> => {
      const paints = new Set<number>()
      named(plant.object, `piston-compressor ${id}`).traverse((it) => {
        const paint = 'isMesh' in it ? (it as Mesh).geometry.getAttribute('paint') : undefined
        for (let i = 0; i < (paint?.count ?? 0); i++) paints.add(paint?.getX(i) ?? -1)
      })
      return paints
    }
    const [blue, navy] = [paintOf('blue')?.index ?? -2, paintOf('navy')?.index ?? -2]
    for (const id of CHILLED) {
      expect(paintsOf(id).has(blue), id).toBe(true)
      expect(paintsOf(id).has(navy), id).toBe(false)
    }
    for (const id of FROZEN) {
      expect(paintsOf(id).has(navy), id).toBe(true)
      expect(paintsOf(id).has(blue), id).toBe(false)
    }
  })

  it('has each part of the design', () => {
    for (const name of [
      'receiver receiver',
      'oil-separator discharge-pipe',
      'expansion-valve high-pressure-valve',
      'expansion-valve flash-gas-valve',
      'control-cabinet',
      'gauge chilled-1',
      'gauge frozen-1',
      'gauge discharge-pipe',
    ]) {
      expect(plant.object.getObjectByName(name), name).toBeDefined()
    }
  })

  it('stays inside the space that it takes in the building', () => {
    const { width_m: width, depth_m: depth, height_m: height } = TYPES['co2-plant']?.look.size ?? {}
    const { min, max } = plant.bounds
    expect(max.x - min.x).toBeLessThanOrEqual((width ?? 0) + 0.02)
    expect(max.z - min.z).toBeLessThanOrEqual((depth ?? 0) + 0.06)
    expect(max.y - min.y).toBeLessThanOrEqual((height ?? 0) + 0.06)
  })

  it('shows which compressors run, and how fast', () => {
    for (const moment of ['mild', 'hot', 'stopped'] as const) {
      const building = at(moment)
      plant.update(readingsOf(building), 0.05)
      for (const id of [...CHILLED, ...FROZEN]) {
        const speed = Number(building.points.get(`${PLANT}/${id}`)?.true_value)
        const bar = named(named(plant.object, `piston-compressor ${id}`), 'speed')
        expect(bar.visible, `${moment} ${id}`).toBe(speed > 1)
        if (speed > 1) expect(bar.scale.x).toBeCloseTo(speed / 100, 6)
        const said = speed > 1 ? `running at ${String(Math.round(speed))} %` : 'standing still'
        expect(plant.describe()).toContain(`${id.replace('-', ' ')} ${said}`)
      }
    }
  })

  it('has a lamp on its cabinet for each compressor, lit while it runs', () => {
    plant.update(readingsOf(at('mild')), 0)
    const isLit = (id: string) => {
      const colour = named(named(plant.object, `lamp ${id}`), 'lamp').userData['signal'] as Color
      return colour.g > 0.5
    }
    expect([...CHILLED, ...FROZEN].filter(isLit)).toEqual(['chilled-1', 'frozen-1', 'frozen-2'])
  })

  it('keeps the needles and the marks of its valves in the picture, however small they are', () => {
    const marks: boolean[] = []
    plant.object.traverse((it) => {
      if (it.name !== 'needle' && it.name !== 'valve-mark') return
      it.traverse((mesh) => {
        if ('isMesh' in mesh) marks.push(mesh.userData['seenFromAfar'] === true)
      })
    })
    expect(marks.length).toBeGreaterThan(4)
    expect(marks).not.toContain(false)
  })

  it('has the calculated level of the liquid in the glass of its receiver', () => {
    const building = at('hot')
    const inside = (building.refrigerant_circuits ?? [])
      .flatMap(({ places }) => places)
      .find(({ at: it }) => it.type === 'inside' && it.part === 'receiver')
    if (!inside) throw new Error('The receiver has no state')
    const level = liquidShareOf('R744', inside.pressure, inside.gas_share)
    expect(level).toBeGreaterThan(0.1)
    expect(level).toBeLessThan(0.95)
    plant.update(readingsOf(building), 0)
    const liquid = named(named(plant.object, 'receiver receiver'), 'liquid')
    expect(liquid.scale.y).toBeCloseTo(level ?? NaN, 6)
  })

  it('lets the camera of its tour go to a compressor, and not to the lamp for it', () => {
    const space = plant.parts.get('frozen-3')
    const cabinet = plant.object.getObjectByName('control-cabinet')
    expect(space?.max.x).toBeLessThan(
      plant.object.position.x + (cabinet?.position.x ?? NaN) - 0.475,
    )
  })

  it('has a way for the refrigerant through every part that it passes', () => {
    const ways = new Set(installation.waysThroughParts.keys())
    const passed = [...refrigerantIn(at('hot')).keys()].filter((it) => /^(cr|gc)-1\//.test(it))
    expect(passed.length).toBe(21)
    for (const way of passed) expect(ways, way).toContain(way)
  })

  it('joins its pipes to those of the building, which begin at its ports', () => {
    const { connections } = installation
    for (const [id, equipment, port] of [
      ['hot-gas-pipe', PLANT, 'hot-gas'],
      ['cooled-gas-pipe', COOLER, 'cooled-gas'],
      ['mc-1-liquid-pipe', PLANT, 'liquid'],
    ] as const) {
      const start = connections?.ways.get(id)?.route[0] ?? [NaN, NaN, NaN]
      const there = get(equipment).ports[port]?.at ?? [NaN, NaN, NaN]
      for (const axis of [0, 1, 2] as const) expect(start[axis], id).toBeCloseTo(there[axis], 3)
    }
  })
})

describe('the cooler on the roof', () => {
  const cooler = get(COOLER)

  it('turns its fans at their calculated speed', () => {
    const wheels: Object3D[] = []
    cooler.object.traverse((it) => {
      if (it.name === 'fan-wheel') wheels.push(it)
    })
    expect(wheels).toHaveLength(3)
    const turned = (percent: number) => {
      for (const wheel of wheels) wheel.rotation.z = 0
      cooler.update({ number: () => percent, isOn: () => false }, 0.05)
      return wheels.map(({ rotation }) => rotation.z)
    }
    const [half, full] = [turned(50), turned(100)]
    for (const [i, angle] of full.entries()) expect(angle).toBeCloseTo(2 * (half[i] ?? 0), 6)
    expect(turned(0)).toEqual([0, 0, 0])
    const fans = Number(at('mild').points.get(`${COOLER}/fans`)?.true_value)
    expect(turned(fans)[0]).toBeCloseTo(((full[0] ?? 0) * fans) / 100, 6)
  })

  it('has warm air above each fan, that is as warm as calculated', () => {
    const { connections, waysThroughParts } = installation
    const streams = streamsOf(connections?.ways ?? new Map(), waysThroughParts, model.rooms)
    const plumes = streams.filter(({ flow }) => flow === `${COOLER}-air-out`)
    expect(plumes).toHaveLength(3)
    for (const { route } of plumes) expect(route.at(-1)?.[1]).toBeGreaterThan(cooler.bounds.max.y)
    const [into, out] = ['in', 'out'].map((it) => at('mild').flows.get(`${COOLER}-air-${it}`))
    expect(out?.start).toBeGreaterThan((into?.start ?? Infinity) + 3)
  })
})

describe('the state above the critical point', () => {
  it('is only reached by a refrigerant that does so on a hot day', () => {
    expect(canPassCriticalPoint('R744')).toBe(true)
    expect(canPassCriticalPoint('R290')).toBe(false)
    expect(boilsAt('R744', CRITICAL.pressure * 1.1)).toBeUndefined()
    // Table 1 of [N6] in the spec has these on a gauge.
    expect(boilsAt('R744', 2550 + 101)).toBeCloseTo(-10, 0)
    expect(boilsAt('R744', 1170 + 101)).toBeCloseTo(-33, 0)
  })

  it.each(['hot-gas-pipe', 'cooled-gas-pipe', `${COOLER}/coil/refrigerant`])(
    'has its colour in %s on a hot day, and not on a mild one',
    (flow) => {
      const states = (moment: Moment) =>
        passing(moment, flow).places.map(({ place }) => stateOf(place))
      expect(new Set(states('hot'))).toEqual(new Set(['supercritical']))
      expect(states('mild')).not.toContain('supercritical')
      const shown = hex(colourAt(passing('hot', flow), 0.5, new Color()))
      expect(shown).toBe(hex(REFRIGERANT.supercritical.colour))
    },
  )

  it('turns hot gas to liquid on the roof only on a mild day', () => {
    const ends = (moment: Moment) => {
      const it = passing(moment, `${COOLER}/coil/refrigerant`)
      return [stateOf(placeAt(it, 0)), stateOf(placeAt(it, 1))]
    }
    expect(ends('mild')).toEqual(['hot-gas', 'liquid'])
    expect(ends('hot')).toEqual(['supercritical', 'supercritical'])
  })
})

describe('the diagram of the plant', () => {
  const draw = (moment: Moment) => {
    const building = at(moment)
    const cycles = cyclesOf(building, PLANT)
    const corners = cornersOf(building, cycles)
    const size = { width: 300, height: 300 }
    return { cycles, corners, picture: pictureOf(cycles, corners, saturationOf('R744'), size) }
  }

  it('has two temperature levels, each with a cycle of its own', () => {
    const { cycles, corners } = draw('mild')
    expect(cycles.map(({ id, isRunning }) => [id, isRunning])).toEqual([
      [`${PLANT}/chilled-gas`, true],
      [`${PLANT}/frozen-gas`, true],
    ])
    const evaporating = corners.filter(({ change }) => change === 'evaporating')
    const [chilled, frozen] = evaporating.map(({ place }) => place.temperature)
    expect(chilled).toBeCloseTo(-10, 0)
    expect(frozen).toBeCloseTo(-33, 0)
  })

  it('names each corner, and no two of them the same', () => {
    const names = draw('hot').corners.map(({ name }) => name)
    expect(names).toEqual([
      'Before the compressor',
      'Behind the compressor',
      'Before the first valve',
      'Behind the first valve',
      'Before the last valve',
      'Behind the valve, chilled',
      'Before the compressor, frozen',
      'Behind the valve, frozen',
    ])
  })

  it('has the high pressure above the critical point on a hot day, and below it on a mild one', () => {
    for (const moment of ['mild', 'hot'] as const) {
      const { corners, picture } = draw(moment)
      const [, hot, cooled] = corners
      const isAbove = moment === 'hot'
      const line = picture.critical?.[1] ?? NaN
      for (const corner of [hot, cooled]) {
        expect((corner?.place.pressure ?? NaN) > CRITICAL.pressure, moment).toBe(isAbove)
        const y = picture.corners.find((it) => it.corner === corner)?.at[1] ?? NaN
        expect(y < line, moment).toBe(isAbove)
      }
    }
  })

  it('gives the line of the cooler the colour of what leaves it', () => {
    const states = (moment: Moment) =>
      draw(moment).picture.sides.flatMap(({ state, part }) => (part === 'gc-1/coil' ? [state] : []))
    expect(new Set(states('mild'))).toEqual(new Set(['liquid']))
    expect(new Set(states('hot'))).toEqual(new Set(['supercritical']))
    const [compressing] = draw('hot').cycles[0]?.sides ?? []
    expect(compressing && stateAfter(compressing)).toBe('supercritical')
  })

  it.each(['mild', 'hot'] as const)('has the values of the labels at its corners: %s', (moment) => {
    const building = at(moment)
    const labels = new Map(sensorLabels(building, PLANT).map(({ id, value }) => [id, value]))
    const corner = (place: string) => {
      const found = draw(moment).corners.find(({ id }) => id === `${PLANT}/${place}`)
      if (!found) throw new Error(`There is no corner ${place}`)
      return found
    }
    expect(corner('chilled-gas').pressure).toBe(labels.get('chilled-pressure'))
    expect(corner('chilled-gas').temperature).toBe(labels.get('chilled-gas'))
    expect(corner('frozen-gas').pressure).toBe(labels.get('frozen-pressure'))
    expect(corner('frozen-gas').temperature).toBe(labels.get('frozen-gas'))
    expect(corner('discharge').pressure).toBe(labels.get('high-pressure'))
    expect(corner('discharge').temperature).toBe(labels.get('hot-gas'))
    // Its sensor is before the open valve past the extra cooling.
    expect(corner('before-high-pressure-valve').temperature).toBe(labels.get('cooled-gas'))
    expect(corner('in-receiver').pressure).toBe(labels.get('receiver-pressure'))
    expect(corner('liquid').temperature).toBe(labels.get('liquid'))
  })

  it('rests when the plant has stopped', () => {
    const { picture, corners } = draw('stopped')
    expect(picture.sides).toEqual([])
    expect(corners.every(({ isResting }) => isResting)).toBe(true)
  })
})

describe('a plant that has stopped', () => {
  it('moves no refrigerant through its parts, the cooler and the pipes between them', () => {
    const parts = [...refrigerantIn(at('stopped')).keys()].filter((it) =>
      /^(cr-1\/|gc-1\/|hot-gas-pipe|cooled-gas-pipe)/.test(it),
    )
    expect(parts).toHaveLength(23)
    for (const part of parts) {
      expect(lookOfRefrigerant(passing('stopped', part).flow), part).toEqual({
        speed: 0,
        strength: 0,
      })
    }
    for (const part of ['hot-gas-pipe', 'cooled-gas-pipe', `${PLANT}/chilled-1/refrigerant`]) {
      expect(lookOfRefrigerant(passing('hot', part).flow).speed, part).toBeGreaterThan(0)
    }
  })

  it('no longer cools the cabinets, which get warmer', () => {
    const risen = (point: string) => {
      const [hot, stopped] = (['hot', 'stopped'] as const).map((moment) =>
        Number(at(moment).points.get(`mc-1/${point}`)?.true_value),
      )
      return (stopped ?? NaN) - (hot ?? NaN)
    }
    expect(risen('air')).toBeGreaterThan(0.3)
    // The food takes hours.
    expect(risen('goods')).toBeLessThan(risen('air'))
    expect(statusOf(at('stopped'), PLANT).text).toBe('Off')
    expect(statusOf(at('stopped'), COOLER).text).toBe('Resting')
  })
})

describe('the pipes to the cabinets', () => {
  const pipes = store.connections.filter(({ medium }) => medium === 'refrigerant')
  const ways = whole.connections?.ways

  it('go from the plant to every cabinet and cold room, and back', () => {
    const cooled = store.equipment.filter(
      ({ type }) =>
        TYPES[type]?.connections.some(({ id }) => id === 'liquid') && type !== 'co2-plant',
    )
    expect(cooled).toHaveLength(40)
    for (const { id } of cooled) {
      for (const pipe of [`${id}-liquid-pipe`, `${id}-gas-pipe`]) {
        expect(ways?.get(pipe)?.route.length, pipe).toBeGreaterThan(1)
      }
    }
  })

  /** All pieces of pipe that carry a connection, with how long they are together. */
  function piecesOf(id: string): number {
    const branches = [...(ways ?? [])].flatMap(([owner, way]) =>
      (way.branches ?? []).filter((it) => owner === id || it.mixedWith?.includes(id) === true),
    )
    return branches.reduce((sum, { route }) => sum + lengthOf(route), 0)
  }

  it('are as long together as the routes in the building file, with nothing twice', () => {
    for (const { id } of pipes) {
      const way = ways?.get(id)
      if (!way?.branches) continue
      expect(piecesOf(id), id).toBeCloseTo(lengthOf(way.route), 2)
    }
    const drawn = [...(ways ?? [])].flatMap(([, { branches = [] }]) => branches)
    const all = drawn.reduce((sum, { route }) => sum + lengthOf(route), 0)
    const routes = pipes.reduce((sum, { id }) => sum + lengthOf(ways?.get(id)?.route ?? []), 0)
    expect(all).toBeLessThan(routes / 4)
  })

  it('are one thick pipe near the plant, which gets thinner from cabinet to cabinet', () => {
    const radii = [...(ways ?? [])]
      .flatMap(([owner, { branches = [] }]) =>
        branches.filter(
          (it) => owner === 'mc-1-gas-pipe' || it.mixedWith?.includes('mc-1-gas-pipe'),
        ),
      )
      .sort((a, b) => b.done[1] - a.done[1])
      .map(({ radius }) => radius)
    expect(radii.length).toBeGreaterThan(10)
    for (const [i, radius] of radii.slice(1).entries()) {
      expect(radius).toBeLessThanOrEqual(radii[i] ?? 0)
    }
    expect(radii[0]).toBeGreaterThan(3 * (radii.at(-1) ?? Infinity))
  })

  it('are drawn in groups that know which pipes are in them', () => {
    const drawn = whole.connections?.object.children ?? []
    for (const { id } of pipes) {
      expect(
        drawn.some((it) => carriedBy(it).includes(id)),
        id,
      ).toBe(true)
      expect(drawn.filter(({ name }) => name === id).length, id).toBeGreaterThan(0)
    }
    const joined = whole.connectedTo('mc-5').flatMap((it) => [...carriedBy(it)])
    expect(joined).toContain('mc-5-liquid-pipe')
    // The pipe that it shares with others is a part of the way to it.
    expect(joined).toContain('mc-1-liquid-pipe')
  })

  it('carry all that passes them together', () => {
    const all = refrigerantIn(at('hot'))
    const ids = ['dc-1-liquid-pipe', 'mc-1-liquid-pipe', 'mc-19-liquid-pipe']
    const [first = '', ...others] = ids
    const sum = ids.reduce((flow, id) => flow + (all.get(id)?.flow ?? 0), 0)
    expect(passingIn(all, first, others)?.flow).toBeCloseTo(sum, 10)
    expect(passingIn(all, first)).toBe(all.get(first))
    expect(passingIn(all, 'gone', ['gone too'])).toBeUndefined()
  })

  it('fit into the drawing on every graphics card, with everything else that flows in the store', () => {
    const streams = streamsOf(ways ?? new Map(), whole.waysThroughParts, store.rooms)
    expect(streams.length).toBeGreaterThan(LARGEST)
    // Also a store that is twice as large
    for (const count of [streams.length, 2 * streams.length]) {
      for (const { image } of Object.values(texturesFor(count))) {
        expect(Math.max(image.width, image.height)).toBeLessThanOrEqual(LARGEST)
      }
    }
  })
})

describe('pipes that share a part of their way', () => {
  const pipe = (id: string, ...route: Point[]): RoutedPipe => ({ id, route, radius: 0.01 })

  it('split where the first of them leaves, also in the middle of a straight piece', () => {
    const shared = shareOf([
      pipe('far', [0, 0, 0], [0, 2, 0], [10, 2, 0]),
      pipe('near', [0, 0, 0], [0, 2, 0], [4, 2, 0], [4, 0, 0]),
    ])
    expect(shared.map(({ ids, route }) => [ids, route])).toEqual([
      [
        ['far', 'near'],
        [
          [0, 0, 0],
          [0, 2, 0],
          [4, 2, 0],
        ],
      ],
      [
        ['far'],
        [
          [4, 2, 0],
          [10, 2, 0],
        ],
      ],
      [
        ['near'],
        [
          [4, 2, 0],
          [4, 0, 0],
        ],
      ],
    ])
    expect(shared[0]?.radius).toBeCloseTo(0.01 * Math.SQRT2, 10)
    expect(shared[0]?.shares).toEqual([
      [0, 0.5],
      [0, 0.75],
    ])
  })

  it('part where one of them slants, also when both go nearly the same way', () => {
    const shared = shareOf([
      pipe('straight', [0, 0, 0], [0, 1, 0], [5, 1, 0]),
      pipe('slanted', [0, 0, 0], [0, 1, 0], [5, 1, 0.5]),
    ])
    expect(shared.map(({ ids, route }) => [ids, route.at(-1)])).toEqual([
      [
        ['straight', 'slanted'],
        [0, 1, 0],
      ],
      [['straight'], [5, 1, 0]],
      [['slanted'], [5, 1, 0.5].map((it) => expect.closeTo(it, 9) as number)],
    ])
  })

  it('come to an end for many that fan out from one place', () => {
    const fan = Array.from({ length: 40 }, (_, i) =>
      pipe(String(i), [0, 0, 0], [0, 1, 0], [9, 1, i * 0.004], [9, 0, i * 0.004]),
    )
    const shared = shareOf(fan)
    for (const { id, route } of fan) {
      const own = shared.filter(({ ids }) => ids.includes(id))
      const ends = own.map((it) => it.route.at(-1)?.[1])
      expect(ends, id).toContain(route.at(-1)?.[1])
    }
  })

  it('stay as they are when they begin in different places', () => {
    const shared = shareOf([pipe('a', [0, 0, 0], [5, 0, 0]), pipe('b', [1, 0, 0], [5, 0, 0])])
    expect(shared.map(({ ids }) => ids)).toEqual([['a'], ['b']])
  })
})

describe('the labels on the plant', () => {
  const plant = get(PLANT)

  it('are those of the circuit, and not those of each compressor', () => {
    expect(plant.sensors.map(({ id }) => id)).toEqual([
      'chilled-pressure',
      'frozen-pressure',
      'high-pressure',
      'receiver-pressure',
      'hot-gas',
      'cooled-gas',
      'liquid',
      'chilled-gas',
      'frozen-gas',
    ])
  })

  it('point at something that nothing hides from the front', () => {
    plant.object.updateMatrixWorld(true)
    const towards = new Vector3(-0.22, 0.15, 1).normalize()
    for (const { id, at: place } of plant.sensors) {
      const camera = place.clone().addScaledVector(towards, 4)
      const ray = new Raycaster(camera, towards.clone().negate(), 0, 4 - 0.1)
      expect(ray.intersectObject(plant.object, true).length, id).toBe(0)
    }
  })
})

describe('the status of the plant', () => {
  const withPoints = (values: Record<string, PointValues>): Building => {
    const building = at('mild')
    return { ...building, points: new Map([...building.points, ...Object.entries(values)]) }
  }

  it('is running while one compressor waits before it may start again', () => {
    const waits = withPoints({
      'cr-1/chilled-2': { commanded: 0, true_value: 0, measured: 0, decider: 'protection' },
    })
    expect(statusOf(waits, PLANT)).toEqual({ light: 'good', text: 'Running' })
  })

  it('is an alarm when its protection has stopped something', () => {
    const tripped = withPoints({ 'cr-1/chilled-high-pressure-alarm': { measured: true } })
    expect(statusOf(tripped, PLANT)).toEqual({ light: 'bad', text: 'Alarm of its protection' })
  })
})

describe('the panel of the plant', () => {
  const keys = (moment: Moment, equipment: string) =>
    Object.fromEntries(
      (equipmentInWords(at(moment), equipment)?.keys ?? []).map((it) => [it.name, it.value]),
    )

  it('has the values of the design', () => {
    const hot = keys('hot', PLANT)
    expect(hot['Hot side']).toMatch(/^9\d\.\d bar, 1\d\d\.\d °C$/)
    expect(hot['Chilled side boils at']).toMatch(/^−(9|10)\.\d °C$/)
    expect(hot['Frozen side boils at']).toMatch(/^−3[34]\.\d °C$/)
    expect(hot['Heat out of cabinets']).toMatch(/ kW$/)
    const power = [...CHILLED, ...FROZEN].reduce(
      (sum, id) => sum + Number(at('hot').points.get(`${PLANT}/${id}-power`)?.true_value),
      0,
    )
    expect(hot['Electricity']).toBe(`${power.toFixed(1)} kW`)
    expect(Number(hot['Cooling for each kW'])).toBeGreaterThan(0)
    expect(keys('stopped', PLANT)['Cooling for each kW']).toBe('stopped')
  })

  it('says what the cooler does with the refrigerant', () => {
    expect(keys('mild', COOLER)['State']).toBe('turns to liquid')
    expect(keys('hot', COOLER)['State']).toBe('cools as dense gas')
    expect(keys('stopped', COOLER)['State']).toBe('stopped')
  })

  it('has the controls of the design, and none for what is not connected', () => {
    const controls = equipmentControls(at('mild'), PLANT)
    expect(controls[0]?.hint?.(false as never).text).toContain('cabinets')
    expect(controls.map(({ name }) => name)).toEqual([
      'Rack running',
      'Chilled setpoint',
      'Frozen setpoint',
      'Receiver setpoint',
    ])
    const [, chilled] = controls
    if (chilled?.kind !== 'slider') throw new Error('It is no slider')
    expect(chilled.format(25.5)).toBe('25.5 bar, −10.0 °C')
    const outdoors = equipmentControls(at('mild'), COOLER).find(
      ({ name }) => name === 'Outdoor temperature',
    )
    expect(outdoors).toMatchObject({ kind: 'slider', max: 35 })
  })

  it('calls the system Refrigeration, because no water is cooled', () => {
    expect(systemsOf(at('mild')).find(({ id }) => id === 'cool')?.name).toBe('Refrigeration')
  })

  it('tells how each part works, and what happens above the critical point', () => {
    for (const equipment of [PLANT, COOLER]) {
      for (const { text, id } of howItWorks(at('hot'), equipment)) expect(text, id).not.toBe('')
    }
    const coil = (moment: Moment) => howItWorks(at(moment), COOLER).find(({ id }) => id === 'coil')
    expect(coil('hot')?.text).toContain('above its critical point now')
    expect(coil('hot')?.live.find(({ name }) => name === 'Out')?.value).toMatch(/^Above critical, /)
    expect(coil('mild')?.text).not.toContain('critical')
  })
})

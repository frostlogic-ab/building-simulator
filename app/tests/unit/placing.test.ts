import { type Mesh, MeshStandardNodeMaterial, type Color, Vector3 } from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import roomsFile from '../../../buildings/one-room/rooms.json'
import { rodsFor } from '../../src/renderer/equipment/electric-heater'
import { createEquipment } from '../../src/renderer/equipment/installation'
import { inGroups, inLibrary, LIBRARY, oneOfEach } from '../../src/renderer/equipment/library'
import type { Readings } from '../../src/renderer/equipment/model'
import { asWideAs, TYPES } from '../../src/renderer/equipment/type'
import {
  firstPlace,
  footprintOf,
  type Found,
  type Line,
  placeAfterStep,
  placeAlong,
  placeIn,
} from '../../src/renderer/placing/place'
import type { Materials } from '../../src/renderer/scene/materials'
import { nearestOf, nextId } from '../../src/renderer/ui/placement'
import { View } from '../../src/renderer/ui/view'
import type { Equipment, PortPoints, Room } from '../../src/shared/api'

/** 12.5 m from west to east, and 8 m from south to north. */
const rooms = roomsFile.rooms as unknown as Room[]
const [office] = rooms
const type = TYPES['electric-heater']
if (!office || !type) throw new Error('The room or the heater is missing')
const size = type.look.size

/** Straight down on a point of the floor. */
const above = (x: number, y: number): Line => ({ from: [x, y, 10], towards: [0, 0, -1] })
const at = (x: number, y: number, front = 180) => placeAlong(above(x, y), rooms, size, front)
const placeOf = (found: Found) => {
  if (!('place' in found)) throw new Error(found.refusal)
  return found.place
}
const refusalOf = (found: Found) => ('refusal' in found ? found.refusal : undefined)

/** Whether the box around the heater is inside the room, in the same way as the core checks it. */
function isInside({ position, rotation_deg: turned }: ReturnType<typeof placeOf>): boolean {
  const isAcross = turned % 180 !== 0
  const [east, north] = isAcross
    ? [size.depth_m / 2, size.width_m / 2]
    : [size.width_m / 2, size.depth_m / 2]
  const { x_m: x, y_m: y } = position
  return x - east >= 0 && x + east <= 12.5 && y - north >= 0 && y + north <= 8
}

describe('A place for equipment', () => {
  it('is where the user points, facing the user', () => {
    expect(placeOf(at(6, 4))).toEqual({
      room: 'room-1',
      position: { x_m: 6, y_m: 4, z_m: 0 },
      rotation_deg: 180,
    })
    expect(placeOf(at(6, 4, 90)).rotation_deg).toBe(90)
  })

  it('has its back against a wall that is close', () => {
    expect(placeOf(at(6, 0.1))).toMatchObject({ position: { y_m: 0.2 }, rotation_deg: 180 })
    expect(placeOf(at(6, 7.9, 0))).toMatchObject({ position: { y_m: 7.8 }, rotation_deg: 0 })
    expect(placeOf(at(0.1, 4))).toMatchObject({ position: { x_m: 0.2 }, rotation_deg: 90 })
    expect(placeOf(at(12.4, 4))).toMatchObject({ position: { x_m: 12.3 }, rotation_deg: 270 })
  })

  it('never turns its back to the user, who looks through the open side', () => {
    expect(placeOf(at(6, 7.9, 180))).toMatchObject({ position: { y_m: 7.8 }, rotation_deg: 180 })
    expect(placeOf(at(6, 0.1, 0))).toMatchObject({ position: { y_m: 0.2 }, rotation_deg: 0 })
  })

  it('is above the floor for what hangs', () => {
    const radiator = TYPES['radiator']
    if (!radiator) throw new Error('The radiator is missing')
    const upstairs = { ...office, position: { x_m: 0, y_m: 0, z_m: 3.6 } }
    const found = placeIn(upstairs, { x: 6, y: 0.1 }, footprintOf(radiator.look), 180)
    expect(placeOf(found).position).toEqual({ x_m: 6, y_m: 0.08, z_m: 3.75 })
    expect(footprintOf(type.look).above_m).toBe(0)
  })

  it('is just below the ceiling for what hangs from it, however high the room is', () => {
    const panel = TYPES['ceiling-panel']
    if (!panel) throw new Error('The ceiling panel is missing')
    for (const [height_m, z_m] of [
      [3.3, 6.65],
      [2.756, 6.1],
    ] as const) {
      const room = {
        ...office,
        position: { x_m: 0, y_m: 0, z_m: 3.6 },
        size: { ...office.size, height_m },
      }
      const found = placeIn(room, { x: 6, y: 4 }, footprintOf(panel.look), 180)
      expect(placeOf(found).position).toEqual({ x_m: 6, y_m: 4, z_m })
    }
  })

  it('takes as much room as the length of a panel asks for', () => {
    const panel = TYPES['ceiling-panel']
    if (!panel) throw new Error('The ceiling panel is missing')
    const long = asWideAs(panel, { sizes: { length: { value: 6, unit: 'm' } } })
    const [usual, longer] = [footprintOf(panel.look), footprintOf(long.look)]
    expect([usual.width_m, longer.width_m]).toEqual([4, 6])
    const narrow = { ...office, size: { ...office.size, width_m: 5 } }
    expect(placeOf(placeIn(narrow, { x: 1, y: 4 }, usual, 0)).position.x_m).toBe(2.03)
    expect(refusalOf(placeIn(narrow, { x: 1, y: 4 }, longer, 0))).toMatch(/does not fit/)
    const model = createEquipment(
      {
        id: 'ceiling-panel-1',
        name: 'Panel',
        type: 'ceiling-panel',
        position: { x_m: 0, y_m: 0, z_m: 0 },
        rotation_deg: 0,
        sizes: { length: { value: 6, unit: 'm' } },
      },
      panel,
      new Proxy({}, { get: () => new MeshStandardNodeMaterial() }) as Materials,
    )
    const { min, max } = model.bounds
    expect(max.x - min.x).toBeCloseTo(6, 2)
    expect(max.y).toBeCloseTo(0.25, 2)
    // Where the core lays the pipes to
    expect(model.ports['heating-supply']?.at[0]).toBeCloseTo(-2.4)
    expect(model.ports['heating-return']?.at[0]).toBeCloseTo(2.4)
  })

  it('is always between the walls', () => {
    for (let x = 0; x <= 12.5; x += 0.25) {
      for (let y = 0; y <= 8; y += 0.25) {
        const place = placeOf(at(x, y))
        expect(isInside(place), `${String(x)}, ${String(y)}: ${JSON.stringify(place)}`).toBe(true)
      }
    }
  })

  it('is not in a wall, not outdoors and not in the sky', () => {
    expect(refusalOf(at(-0.2, 4))).toMatch(/^There is a wall here/)
    expect(refusalOf(at(6, 8.3))).toMatch(/^There is a wall here/)
    expect(refusalOf(at(6, 20))).toMatch(/^Point at the floor/)
    const up: Line = { from: [6, 4, 1], towards: [0, 1, 0.2] }
    expect(refusalOf(placeAlong(up, rooms, size, 0))).toMatch(/^Point at the floor/)
    const fromBelow: Line = { from: [6, 4, -5], towards: [0, 0, 1] }
    expect(refusalOf(placeAlong(fromBelow, rooms, size, 0))).toMatch(/^Point at the floor/)
  })

  it('is on the floor that is met first', () => {
    const upstairs = { ...office, id: 'upstairs', position: { x_m: 0, y_m: 0, z_m: 4 } }
    const both = [office, upstairs]
    expect(placeOf(placeAlong(above(6, 4), both, size, 0)).room).toBe('upstairs')
  })

  it('does not exist in a room that is too small', () => {
    const cupboard = { ...office, size: { width_m: 0.6, depth_m: 0.6, height_m: 2 } }
    expect(refusalOf(placeIn(cupboard, { x: 0.3, y: 0.3 }, size, 0))).toMatch(/does not fit/)
  })

  it('starts in the middle of the largest room', () => {
    const small = { ...office, id: 'small', size: { ...office.size, width_m: 3 } }
    expect(placeOf(firstPlace([small, office], size, 0))).toMatchObject({
      room: 'room-1',
      position: { x_m: 6.25, y_m: 4 },
    })
    expect(refusalOf(firstPlace([], size, 0))).toBeDefined()
  })
})

describe('A step with an arrow key', () => {
  const STEP = 0.25
  type Way = readonly [east: number, north: number]
  const walk = (from: ReturnType<typeof placeOf>, [x, y]: Way, steps: number, front: number) => {
    let place = from
    for (let i = 0; i < steps; i += 1) {
      const step = { x: x * STEP, y: y * STEP }
      const next = placeAfterStep(office, place, step, size, front)
      // As in the picture: where it cannot go, it stays.
      if ('place' in next) place = next.place
      expect(isInside(place)).toBe(true)
    }
    return place
  }
  const ways: Way[] = [
    [1, 0],
    [-1, 0],
    [0, 1],
    [0, -1],
  ]

  it('takes it to every wall and away again, whichever side is open', () => {
    for (const front of [0, 90, 180, 270]) {
      for (const [x, y] of ways) {
        const atWall = walk(placeOf(at(6, 4, front)), [x, y], 60, front)
        const back = walk(atWall, [-x, -y], 1, front)
        const moved =
          (atWall.position.x_m - back.position.x_m) * x +
          (atWall.position.y_m - back.position.y_m) * y
        expect(moved, `${String(x)}, ${String(y)}, front ${String(front)}`).toBeGreaterThan(0.2)
        // All the way to the other side
        const across = walk(back, [-x, -y], 60, front).position
        const reached = x === 0 ? across.y_m : across.x_m
        const far = x === 0 ? 8 : 12.5
        expect(x + y > 0 ? reached : far - reached).toBeLessThan(0.55)
      }
    }
  })

  it('leaves the place against the west wall', () => {
    const start = { room: 'room-1', position: { x_m: 0.2, y_m: 4, z_m: 0 }, rotation_deg: 90 }
    const step = walk(start, [1, 0], 1, 180)
    expect(step).toMatchObject({ rotation_deg: 180 })
    expect(step.position.x_m).toBeGreaterThan(0.4)
    expect(walk(step, [1, 0], 4, 180).position.x_m).toBeGreaterThan(1.4)
    expect(walk(step, [-1, 0], 2, 180)).toEqual(start)
  })

  it('goes along a wall without leaving it, and along a line beside it without being drawn', () => {
    const start = { room: 'room-1', position: { x_m: 6, y_m: 0.2, z_m: 0 }, rotation_deg: 180 }
    expect(walk(start, [1, 0], 4, 180).position).toEqual({ x_m: 7, y_m: 0.2, z_m: 0 })
    const beside = walk(start, [0, 1], 1, 180)
    expect(beside.position.y_m).toBe(0.45)
    expect(walk(beside, [1, 0], 4, 180).position).toEqual({ x_m: 7, y_m: 0.45, z_m: 0 })
  })
})

describe('The library', () => {
  it('has the types that are marked as placeable', () => {
    const single = LIBRARY.filter(({ version }) => version === undefined)
    expect(single.map(({ id, name, summary }) => [id, name, summary])).toEqual([
      ['borehole-field', 'Borehole field', '60 kW'],
      ['ceiling-panel', 'Ceiling heating panel', '4 m'],
      ['chilled-beam', 'Chilled beam', '2.4 m'],
      ['co2-plant', 'CO₂ refrigeration plant', '23 m³/h'],
      ['electric-heater', 'Electric heater', '2 kW, thermostat'],
      ['entrance', 'Entrance with air curtain', '2.5 m'],
      ['radiator', 'Radiator', '1.5 kW'],
      ['room-cooler', 'Room cooler', '8 kW'],
      ['server-rack', 'Server rack', '12 kW'],
      ['tap', 'Taps', '1 pcs'],
      ['weather-station', 'Weather station', ''],
    ])
  })

  it('has a type that comes in several lengths or kinds once for each of them', () => {
    const of = (type: string) =>
      LIBRARY.filter(({ id }) => id === type).map(({ name, summary }) => `${name}: ${summary}`)
    expect(of('chilled-cabinet')).toEqual([
      'Chilled cabinet: With doors, 1.25 m',
      'Chilled cabinet: With doors, 2.5 m',
      'Chilled cabinet: With doors, 3.75 m',
      'Chilled cabinet: Open, 2.5 m',
      'Chilled cabinet: Open, 3.75 m',
      'Chilled cabinet: For meat, with doors, 2.5 m',
    ])
    expect(of('deli-counter')).toHaveLength(3)
    expect(of('tall-freezer')).toHaveLength(3)
    expect(of('freezer-island')).toHaveLength(3)
    expect(of('plug-in-cabinet')).toHaveLength(3)
    expect(of('ceiling-cooler')).toContain('Ceiling cooler: Meat storage, 3 kW')
    // Who puts another type in the place of equipment chooses its sizes there.
    const once = oneOfEach(LIBRARY).map(({ id }) => id)
    expect(once).toEqual([...new Set(LIBRARY.map(({ id }) => id))])
  })

  it('finds the version that was chosen, with its sizes', () => {
    const open = inLibrary({}, 'chilled-cabinet', 'open-375')
    expect(open?.version?.sizes).toMatchObject({ length: { value: 3.75 }, front: { value: 2 } })
    expect(inLibrary({}, 'chilled-cabinet')?.version?.id).toBe('doors-125')
    expect(inLibrary({}, 'chilled-cabinet', 'colour')).toBeUndefined()
  })

  it('says why something cannot be placed yet', () => {
    const obstacles = LIBRARY.filter(({ obstacle }) => obstacle !== '')
    expect(obstacles.map(({ id, obstacle }) => [id, obstacle])).toEqual([
      ['weather-station', 'Stands outside the rooms, where nothing can be placed yet'],
    ])
  })

  it('says what each type must be connected to', () => {
    const needs = oneOfEach(LIBRARY).map(({ id, needs }) => [id, needs])
    expect(needs).toEqual([
      ['borehole-field', ['refrigerant in', 'refrigerant out']],
      ['ceiling-cooler', ['liquid', 'gas']],
      ['ceiling-panel', ['heating supply', 'heating return']],
      ['chilled-beam', ['cold water supply', 'cold water return']],
      ['chilled-cabinet', ['liquid', 'gas']],
      ['cloth-duct', ['air in']],
      ['co2-plant', ['chilled gas', 'frozen gas', 'liquid', 'hot gas', 'cooled gas']],
      ['deli-counter', ['liquid', 'gas']],
      ['electric-heater', []],
      ['entrance', ['heating supply', 'heating return']],
      ['freezer-island', ['liquid', 'gas']],
      ['plug-in-cabinet', []],
      ['radiator', ['heating supply', 'heating return']],
      ['room-cooler', ['cold water supply', 'cold water return']],
      ['server-rack', []],
      ['tall-freezer', ['liquid', 'gas']],
      ['tap', ['cold water', 'hot water']],
      ['weather-station', []],
    ])
  })

  it('has its types in groups, by what they are made of', () => {
    const groups = inGroups(oneOfEach(LIBRARY)).map(({ name, items }) => [
      name,
      items.map(({ id }) => id),
    ])
    expect(groups).toEqual([
      ['Heating', ['ceiling-panel', 'electric-heater', 'radiator']],
      ['Tap water', ['tap']],
      [
        'Refrigerated cabinets',
        ['chilled-cabinet', 'deli-counter', 'freezer-island', 'plug-in-cabinet', 'tall-freezer'],
      ],
      [
        'Cooling and heat pumps',
        ['borehole-field', 'ceiling-cooler', 'chilled-beam', 'co2-plant', 'room-cooler'],
      ],
      ['Ventilation', ['cloth-duct', 'entrance']],
      ['Servers', ['server-rack']],
      ['Sensors', ['weather-station']],
    ])
  })

  it('suggests the best place for each port that is open', () => {
    const at = (id: string, port: string) => ({ at: { id, port }, length_m: 5, is_at_work: true })
    const port = (name: string, change: Partial<PortPoints>): PortPoints => ({
      port: name,
      medium: 'water',
      direction: 'in',
      required: true,
      connected_to: [],
      points: [at('valve-1', 'outlet'), at('source-1', 'supply')],
      ...change,
    })
    const ports = [
      port('supply', {}),
      port('return', { connected_to: [{ id: 'source-1', port: 'return' }] }),
      port('drain', { points: [] }),
      port('extra', { required: false }),
    ]
    expect(nearestOf(ports)).toEqual({ supply: { id: 'valve-1', port: 'outlet' } })
  })

  it('gives new equipment the first number that is free', () => {
    expect(nextId('radiator', [{ id: 'ahu-1' }])).toEqual({ id: 'radiator-1', number: 1 })
    const taken = [{ id: 'radiator-1' }, { id: 'radiator-3' }]
    expect(nextId('radiator', taken)).toEqual({ id: 'radiator-2', number: 2 })
  })
})

describe('Placing', () => {
  it('ends when the user looks at something else', () => {
    const view = new View()
    const placing = { type: 'electric-heater' }
    const others: (() => void)[] = [
      () => (view.selected = { kind: 'room', id: 'room-1' }),
      () => (view.system = 'air'),
      () => (view.system = 'all'),
      () => (view.screen = 'bms'),
    ]
    for (const other of others) {
      view.placing = placing
      expect(view).toMatchObject({ placing, selected: null, system: 'all', screen: 'building' })
      other()
      expect(view.placing).toBeNull()
    }
  })
})

describe('The electric heater', () => {
  const shared = new MeshStandardNodeMaterial()
  const materials = new Proxy({} as Materials, { get: () => shared })
  const heater = (power: number, turned = 0): Equipment => ({
    id: 'heater-1',
    name: 'Heater',
    type: 'electric-heater',
    room: 'room-1',
    position: { x_m: 6, y_m: 4, z_m: 0 },
    rotation_deg: turned,
    sizes: { power: { value: power, unit: 'kW' } },
  })
  const giving = (power: number): Readings => ({
    number: (point) => (point === 'heater-1/power' ? power : undefined),
    isOn: () => true,
  })

  it('glows as strongly as its true power', () => {
    const model = createEquipment(heater(4), type, materials)
    const rods = model.object.getObjectByName('rods')?.children[0] as Mesh | undefined
    const brightness = () => (rods?.userData['signal'] as Color).r
    const seen = [0, 1, 2, 4].map((power) => {
      model.update(giving(power), 0.1)
      return [brightness(), model.describe()] as const
    })
    expect(seen.map(([, words]) => words)).toEqual([
      'Heater: dark',
      'Heater: glowing at 25 %',
      'Heater: glowing at 50 %',
      'Heater: glowing at 100 %',
    ])
    const [off = 0, quarter = 0, half = 0, full = 0] = seen.map(([red]) => red)
    expect(off).toBeLessThan(0.05)
    expect(half - off).toBeCloseTo((full - off) / 2)
    expect(quarter - off).toBeCloseTo((full - off) / 4)
  })

  it('has more rods when it is larger', () => {
    expect([0.5, 2, 3, 6].map(rodsFor)).toEqual([2, 3, 4, 8])
  })

  it('takes the space that its equipment.json gives, however it is turned', () => {
    for (const turned of [0, 90]) {
      const { bounds, sensors } = createEquipment(heater(2, turned), type, materials)
      const space = bounds.getSize(new Vector3())
      const [x, z] = turned === 0 ? [size.width_m, size.depth_m] : [size.depth_m, size.width_m]
      expect(space.x).toBeCloseTo(x, 2)
      expect(space.z).toBeCloseTo(z, 2)
      expect(bounds.min.y).toBeCloseTo(0, 2)
      expect(space.y).toBeLessThanOrEqual(size.height_m)
      expect(sensors.map(({ id }) => id)).toEqual(['power', 'room-temperature'])
      const near = bounds.clone().expandByScalar(0.01)
      for (const { at } of sensors) expect(near.containsPoint(at)).toBe(true)
    }
  })
})

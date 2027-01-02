import { Box3, MeshStandardNodeMaterial } from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import connectionsFile from '../../../templates/supermarket/connections.json'
import constructionsFile from '../../../templates/supermarket/constructions.json'
import equipmentFile from '../../../templates/supermarket/equipment.json'
import roomsFile from '../../../templates/supermarket/rooms.json'
import templateFile from '../../../templates/supermarket/template.json'
import { planOf } from '../../src/renderer/building/plan'
import { boreholesInGround } from '../../src/renderer/building/routes'
import { rockUnder } from '../../src/renderer/building/surroundings'
import { createEquipment, Installation } from '../../src/renderer/equipment/installation'
import { fitsRoom, TYPES } from '../../src/renderer/equipment/type'
import type { Point } from '../../src/renderer/scene/geometry'
import type { Materials } from '../../src/renderer/scene/materials'
import { chosenIn, defaultsOf, problemWith } from '../../src/renderer/ui/start/options'
import type {
  Connection,
  Construction,
  Equipment,
  Room,
  TemplateOption,
} from '../../src/shared/api'

const shared = new MeshStandardNodeMaterial()
const materials = new Proxy({} as Materials, { get: () => shared })

const FIELD = 'bf-1'
const BOREHOLES = 'boreholes/water'

/** What the option adds to the store. */
const added = (list: string): unknown[] =>
  templateFile.options
    .flatMap(({ kind }) => ('switch' in kind ? (kind.switch?.adds ?? []) : []))
    .filter((it) => it.list === list)
    .flatMap(({ items }) => items as unknown[])

const store = {
  equipment: [...equipmentFile.equipment, ...added('equipment')] as unknown as Equipment[],
  connections: [...connectionsFile.connections, ...added('connections')] as unknown as Connection[],
  rooms: roomsFile.rooms as unknown as Room[],
  constructions: constructionsFile.constructions as unknown as Construction[],
}

const installation = new Installation(materials)
installation.build(store)
const branches = installation.get(FIELD)?.ways[BOREHOLES]?.branches ?? []
const plan = planOf({ ...store, window_types: [] })
/** Those that go down in a hole. The water in them has given half of its heat at the bottom. */
const down = branches.filter(({ done: [from, to] }) => from === 0 && to === 0.5)
const up = branches.filter(({ done: [from, to] }) => from === 0.5 && to === 1)
const heights = (route: readonly Point[]) => route.map(([, y]) => y)

describe('the boreholes of a store', () => {
  it('are there when the option is on, and the store has none without it', () => {
    expect(equipmentFile.equipment.some(({ type }) => type === 'borehole-field')).toBe(false)
    expect(added('equipment')).toHaveLength(1)
    expect(down).toHaveLength(10)
    expect(up).toHaveLength(10)
  })

  it('go down into the rock, as far apart as they are', () => {
    const rock = rockUnder(plan)
    const places = down.map(({ route }) => {
      const [first, last] = [route[0], route.at(-1)]
      if (!first || !last) throw new Error('A borehole has no way')
      expect(last[1]).toBeLessThan(rock - 5)
      expect(first[1]).toBeGreaterThan(rock)
      expect(heights(route)).toEqual(heights(route).toSorted((a, b) => b - a))
      return last
    })
    const steps = places.slice(1).map((at, i) => {
      const before = places[i] ?? at
      return Math.hypot(at[0] - before[0], at[2] - before[2])
    })
    for (const step of steps) expect(step).toBeCloseTo(7, 3)
  })

  it('share the brine, so that what flows along the row is less after each of them', () => {
    // 3.5 l/s in ten pipes that are 35 mm wide inside
    for (const { beside, radius } of [...down, ...up]) {
      expect(0.0035 / (beside * Math.PI * radius ** 2)).toBeCloseTo(0.36, 2)
    }
    const along = branches.filter(({ done: [from, to] }) => from === 0 && to === 0)
    // All of it leaves the building. The pipe then ends with what one borehole gets.
    expect(along[0]?.beside).toBe(1)
    expect(Math.max(...along.map(({ beside }) => beside))).toBeCloseTo(10)
  })

  it('are only so many as the ground that is drawn has place for', () => {
    const ends = { from: [0, 0, 0] as Point, to: [1, 0, 0] as Point }
    expect(boreholesInGround(ends, plan, 3, 7).down).toHaveLength(3)
    const many = boreholesInGround(ends, plan, 80, 20).down
    expect(many.length).toBeGreaterThan(2)
    expect(many.length).toBeLessThan(10)
  })
})

describe('the unit of a borehole field', () => {
  const type = TYPES['borehole-field']
  if (!type) throw new Error('There is no such type')

  it('fits in its own space, whatever it is built for', () => {
    const [equipment] = added('equipment') as Equipment[]
    if (!equipment) throw new Error('The option adds nothing')
    for (const power of [10, 60, 300]) {
      const sizes = { ...equipment.sizes, 'cooling-power': { value: power, unit: 'kW' } }
      const at = { position: { x_m: 0, y_m: 0, z_m: 0 }, rotation_deg: 0 }
      // Alone it has no ground to lie in.
      const model = createEquipment({ ...equipment, ...at, sizes }, type, materials)
      const box = new Box3().setFromObject(model.object)
      const { width_m: width, depth_m: depth, height_m: height } = type.look.size
      expect(box.min.y).toBeGreaterThan(-0.05)
      expect(box.max.y).toBeLessThan(height + 0.1)
      expect(box.max.x - box.min.x).toBeLessThan(width + 0.1)
      expect(box.max.z - box.min.z).toBeLessThan(depth + 0.1)
    }
  })

  it('can be put in a room, and so can the plant that it cools', () => {
    expect(fitsRoom(type)).toBe(true)
    const plant = TYPES['co2-plant']
    // It also works outside of a room.
    expect(plant?.needs_room).toBe(false)
    expect(plant && fitsRoom(plant)).toBe(true)
  })
})

describe('an option that is on or off', () => {
  const option: TemplateOption = {
    id: 'cooling',
    name: 'Cooling',
    description: null,
    kind: { type: 'switch', default: false },
  }

  it('is off until someone turns it on', () => {
    const values = defaultsOf([option])
    expect(values).toEqual({ cooling: false })
    expect(chosenIn([option], values)).toEqual({})
    expect(chosenIn([option], { cooling: true })).toEqual({ cooling: true })
    expect(problemWith(option.kind, true)).toBe('')
  })
})

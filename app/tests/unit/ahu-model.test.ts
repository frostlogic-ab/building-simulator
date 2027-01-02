import {
  Box3,
  InstancedMesh,
  Matrix4,
  Mesh,
  MeshStandardNodeMaterial,
  type Object3D,
  Quaternion,
  Vector3,
} from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import connectionsFile from '../../../buildings/one-room/connections.json'
import equipmentFile from '../../../buildings/one-room/equipment.json'
import roomsFile from '../../../buildings/one-room/rooms.json'
import { airStreams } from '../../src/renderer/equipment/ahu'
import { createEquipment, Installation } from '../../src/renderer/equipment/installation'
import type { EquipmentModel, Readings } from '../../src/renderer/equipment/model'
import { PARTS, type PartName, partNamed } from '../../src/renderer/equipment/parts'
import { coilDepth } from '../../src/renderer/equipment/parts/coil'
import { FAN_SPEED } from '../../src/renderer/equipment/parts/fan'
import type { PartRequest } from '../../src/renderer/equipment/parts/part'
import { TYPES } from '../../src/renderer/equipment/type'
import type { Materials } from '../../src/renderer/scene/materials'
import type { Connection, Equipment, Room } from '../../src/shared/api'

/** Stands in for the library, which needs a browser to load its images. */
const shared = new MeshStandardNodeMaterial()
const materials = new Proxy({} as Materials, { get: () => shared })

const building = {
  equipment: equipmentFile.equipment as unknown as Equipment[],
  connections: connectionsFile.connections as unknown as Connection[],
  rooms: roomsFile.rooms as unknown as Room[],
}

/** The building with other sizes of its unit. */
function withSizes(sizes: Record<string, number>) {
  const equipment = building.equipment.map((it) => {
    if (it.id !== 'ahu-1') return it
    const changed = Object.entries(sizes).map(([id, value]) => [id, { ...it.sizes?.[id], value }])
    return { ...it, sizes: { ...it.sizes, ...Object.fromEntries(changed) } as Equipment['sizes'] }
  })
  return { ...building, equipment }
}

function build(model: typeof building = building): { all: Installation; unit: EquipmentModel } {
  const all = new Installation(materials)
  all.build(model)
  const unit = all.get('ahu-1')
  if (!unit) throw new Error('The unit is missing')
  return { all, unit }
}

/** The unit by itself, where each part still has its own shapes. In a building they are drawn as one. */
function alone(model: typeof building = building): EquipmentModel {
  const [equipment, type] = [model.equipment.find(({ id }) => id === 'ahu-1'), TYPES['ahu']]
  if (!equipment || !type) throw new Error('The unit is missing')
  return createEquipment(equipment, type, materials)
}

/** What the unit reports, in the points of the core. */
function reading(values: Record<string, number | boolean>): Readings {
  const at = (point: string) => values[point.replace('ahu-1/', '')]
  return {
    number: (point) => {
      const value = at(point)
      return typeof value === 'number' ? value : undefined
    },
    isOn: (point) => at(point) === true,
  }
}

const RUNNING = {
  running: true,
  dampers: 100,
  'supply-fan': 100,
  'extract-fan': 60,
  wheel: 100,
  'heating-valve': 40,
  'filter-pressure-drop': 80,
}
const STOPPED = Object.fromEntries(
  Object.keys(RUNNING).map((id) => [id, id === 'running' ? false : 0]),
)

/** What has this name in the unit, and then what has the next name in that. */
function find(object: Object3D, ...names: string[]): Object3D {
  return names.reduce((from, name) => {
    // Meshes have the name of their material, which can be the same as that of a part.
    const found = from.children.find((it) => it.name === name)
    if (!found) throw new Error(`"${from.name}" has no "${name}"`)
    return found
  }, object)
}

/** How far each blade of a damper is turned in the picture, in radians. */
function bladesOf(unit: EquipmentModel, damper: string): number[] {
  const meshes = find(unit.object, damper, 'blades').children
  const turns = meshes.map((mesh) => {
    if (!(mesh instanceof InstancedMesh)) throw new Error('The blades are not drawn in one go')
    const place = new Matrix4()
    return Array.from({ length: mesh.count }, (_, i) => {
      mesh.getMatrixAt(i, place)
      return Math.atan2(place.elements[1], place.elements[0])
    })
  })
  const [first = []] = turns
  if (first.length < 2) throw new Error('There are no blades')
  for (const others of turns) expect(others).toEqual(first)
  return first
}

/** How fast something turns, in radians a second, whichever way. */
function turnRate(unit: EquipmentModel, readings: Readings, ...names: string[]): number {
  const object = find(unit.object, ...names)
  const [step, steps] = [1 / 60, 30]
  let sum = 0
  for (let i = 0; i < steps; i++) {
    const before = new Quaternion().copy(object.quaternion)
    unit.update(readings, step)
    sum += before.angleTo(object.quaternion)
  }
  return sum / (step * steps)
}

const sizeOf = (object: Object3D) => new Box3().setFromObject(object).getSize(new Vector3())

describe('moving parts', () => {
  it('turns each fan as fast as its true speed', () => {
    const { unit } = build()
    const rate = (fan: string, values: Record<string, number | boolean>) =>
      turnRate(unit, reading(values), `fan ${fan}`, 'fan-wheel')
    expect(rate('supply-fan', RUNNING)).toBeCloseTo(FAN_SPEED, 3)
    expect(rate('extract-fan', RUNNING)).toBeCloseTo(FAN_SPEED * 0.6, 3)
    expect(rate('supply-fan', { ...RUNNING, 'supply-fan': 30 })).toBeCloseTo(FAN_SPEED * 0.3, 3)
  })

  it('turns the wheel slowly, as fast as its true speed', () => {
    const { unit } = build()
    const full = turnRate(unit, reading(RUNNING), 'wheel wheel', 'heat-wheel')
    const half = turnRate(unit, reading({ ...RUNNING, wheel: 50 }), 'wheel wheel', 'heat-wheel')
    expect(full).toBeGreaterThan(0.5)
    expect(full).toBeLessThan(2.5)
    expect(half).toBeCloseTo(full / 2, 3)
  })

  it('stands still when stopped, and closes the dampers', () => {
    const { unit } = build()
    unit.update(reading(RUNNING), 1)
    const stopped = reading(STOPPED)
    expect(turnRate(unit, stopped, 'fan supply-fan', 'fan-wheel')).toBe(0)
    expect(turnRate(unit, stopped, 'fan extract-fan', 'fan-wheel')).toBe(0)
    expect(turnRate(unit, stopped, 'wheel wheel', 'heat-wheel')).toBe(0)
    for (const damper of ['damper outdoor-damper', 'damper exhaust-damper']) {
      for (const turn of bladesOf(unit, damper)) expect(turn).toBeCloseTo(0)
    }
    expect(unit.describe()).toContain('supply fan standing still')
    expect(unit.describe()).toContain('outdoor damper closed')
  })

  it('turns nothing while the time of the building stands still', () => {
    const { unit } = build()
    const fan = find(unit.object, 'fan supply-fan', 'fan-wheel')
    const before = fan.rotation.x
    unit.update(reading(RUNNING), 0)
    expect(fan.rotation.x).toBe(before)
  })

  it('opens the dampers and the valve as far as they truly are', () => {
    const { unit } = build()
    const mark = find(unit.object, 'valve heating-valve', 'valve-mark')
    const heights = [0, 50, 100].map((percent) => {
      unit.update(reading({ ...RUNNING, dampers: percent, 'heating-valve': percent }), 0.1)
      const turned = ((percent / 100) * Math.PI) / 2
      // Each one turns the other way than the one next to it.
      bladesOf(unit, 'damper outdoor-damper').forEach((turn, i) => {
        expect(turn).toBeCloseTo(i % 2 === 0 ? turned : -turned)
      })
      return mark.position.y
    })
    expect(heights).toEqual([...heights].sort((a, b) => a - b))
    expect(new Set(heights).size).toBe(3)
  })

  it('shows with its lamp whether it runs, is stopped, or protects itself from frost', () => {
    const { unit } = build()
    const lamp = find(unit.object, 'controller-box', 'lamp')
    const colour = (values: Record<string, number | boolean>) => {
      unit.update(reading(values), 0.1)
      return { ...(lamp.userData['signal'] as object) } as { r: number; g: number; b: number }
    }
    const [running, stopped] = [colour(RUNNING), colour(STOPPED)]
    const frost = colour({ ...STOPPED, 'frost-alarm': true })
    expect(running.g).toBeGreaterThan(running.r * 2)
    expect(stopped.r).toBeGreaterThan(stopped.b * 2)
    expect(stopped.g).toBeGreaterThan(0.3)
    expect(frost.r).toBeGreaterThan(frost.g * 2)
    expect(unit.describe()).toContain('frost')
  })
})

describe('sizes', () => {
  it('has a larger coil and a longer unit for more power', () => {
    const [usual, large] = [alone(), alone(withSizes({ 'coil-power': 7 }))]
    const coil = (unit: EquipmentModel) => sizeOf(find(unit.object, 'coil coil'))
    expect(coil(large).x).toBeGreaterThan(coil(usual).x + 0.03)
    expect(sizeOf(large.object).x).toBeGreaterThan(sizeOf(usual.object).x + 0.03)
  })

  it('has larger fans and a larger unit for more air', () => {
    const [usual, large] = [alone(), alone(withSizes({ 'air-flow': 400 }))]
    const fan = (unit: EquipmentModel) => sizeOf(find(unit.object, 'fan supply-fan', 'fan-wheel'))
    expect(fan(large).y).toBeGreaterThan(fan(usual).y * 1.2)
    for (const axis of ['x', 'y', 'z'] as const) {
      expect(sizeOf(large.object)[axis]).toBeGreaterThan(sizeOf(usual.object)[axis])
    }
  })

  it('is as large as equipment.json says for the building it was drawn for', () => {
    const { size } = TYPES['ahu']?.look ?? {}
    const { x, y } = sizeOf(find(alone().object, 'casing'))
    expect(x).toBeCloseTo(size?.width_m ?? 0, 1)
    expect(y).toBeCloseTo(size?.height_m ?? 0, 1)
  })

  // The smallest and the largest that equipment.json allows, and a coil that cannot be large enough
  it.each([
    { 'air-flow': 50, 'coil-power': 0.5 },
    { 'air-flow': 5000, 'coil-power': 150 },
    { 'air-flow': 150, 'coil-power': 500 },
  ])('keeps the parts apart and inside the casing with %o', (sizes) => {
    const unit = alone(withSizes(sizes))
    unit.object.rotation.y = 0
    unit.object.updateMatrixWorld(true)
    const box = (name: string) => new Box3().setFromObject(find(unit.object, name))
    const casing = box('casing')
    for (const row of [
      [
        'coil coil',
        'fan supply-fan',
        'wheel wheel',
        'filter supply-filter',
        'damper outdoor-damper',
      ],
      ['filter extract-filter', 'wheel wheel', 'fan extract-fan', 'damper exhaust-damper'],
    ]) {
      const parts = row.map(box)
      parts.forEach((part, i) => {
        expect(casing.containsBox(part), `${row[i] ?? ''} is inside`).toBe(true)
        const next = parts[i + 1]
        if (next) expect(next.min.x, row[i + 1]).toBeGreaterThan(part.max.x - 0.03)
      })
    }
  })

  it('calculates the coil from the temperatures: two rows of tubes for this building', () => {
    const sizes = { power: 4, 'air-flow': 150, 'air-in': 5, 'water-in': 65, 'water-out': 40 }
    // 181 W/K of air is warmed by 22 K. The water is on average 36.5 K warmer: 110 W/K.
    expect(coilDepth(sizes, 0.33)).toBeCloseTo(110 / 6000 / 0.33, 2)
    expect(coilDepth({ ...sizes, 'water-in': 90 }, 0.33)).toBeLessThan(coilDepth(sizes, 0.33))
  })
})

describe('sensors', () => {
  it('are where the air or the water is that they measure', () => {
    const { unit } = build()
    const places = new Map(
      unit.sensors.map(({ id, at }) => [id, unit.object.worldToLocal(at.clone())]),
    )
    const at = (id: string) => {
      const place = places.get(id)
      if (!place) throw new Error(`There is no sensor "${id}"`)
      return place
    }
    const part = (name: string) => find(unit.object, name).position
    // The supply air goes from the right to the left, in the lower deck.
    const order = ['supply-air', 'after-wheel', 'outdoor-air'].map((id) => at(id).x)
    expect(order).toEqual([...order].sort((a, b) => a - b))
    expect(at('supply-air').x).toBeLessThan(part('coil coil').x)
    expect(at('after-wheel').x).toBeGreaterThan(part('fan supply-fan').x)
    expect(at('after-wheel').x).toBeLessThan(part('wheel wheel').x)
    expect(at('after-wheel').y).toBeCloseTo(part('fan supply-fan').y)
    expect(at('extract-air').y).toBeCloseTo(part('filter extract-filter').y)
    expect(at('air-flow').distanceTo(part('fan supply-fan'))).toBeCloseTo(0)
    expect(at('filter-pressure-drop').distanceTo(part('gauge supply-filter'))).toBeCloseTo(0)
    const pipe = unit.ports['heating-return']?.at ?? [0, 0, 0]
    expect(
      unit.object.localToWorld(at('coil-return-water')).distanceTo(new Vector3(...pipe)),
    ).toBeCloseTo(0)
  })

  it('are in the middle of equipment that measures the room', () => {
    const model = build().all.get('room-unit-1')
    const [sensor] = model?.sensors ?? []
    expect(sensor?.at).toEqual(model?.bounds.getCenter(new Vector3()))
  })
})

describe('connections', () => {
  it('follows the air through the body in equipment.json', () => {
    const type = TYPES['ahu']
    if (!type) throw new Error('There is no air handling unit')
    expect(airStreams(type)).toEqual([
      {
        enters: 'outdoor-air',
        leaves: 'supply-air',
        parts: ['outdoor-damper', 'supply-filter', 'wheel', 'supply-fan', 'coil'],
      },
      {
        enters: 'extract-air',
        leaves: 'exhaust-air',
        parts: ['extract-filter', 'wheel', 'extract-fan', 'exhaust-damper'],
      },
    ])
  })

  it('has a port for every duct and pipe in the building, at the unit where it stands', () => {
    const { all, unit } = build()
    // A cable goes as its file says, and needs no port.
    for (const { from, to } of building.connections.filter((it) => it.medium !== 'electricity')) {
      for (const { id, port } of [from, to]) {
        if (id === 'outdoor' || id === 'room-1') continue
        const at = all.get(id)?.ports[port]?.at
        if (!at) throw new Error(`${id} has no port ${port}`)
        const model = all.get(id)
        expect(
          model?.bounds
            .clone()
            .expandByScalar(0.03)
            .containsPoint(new Vector3(...at)),
        ).toBe(true)
      }
    }
    expect(unit.object.position.toArray()).toEqual([4, 3.3, -5.5])
  })

  it('takes the ducts into the room, and the exhaust air above the unit', () => {
    const { all } = build()
    const bounds = new Box3()
    const ducts = building.connections.filter(({ medium }) => medium === 'air')
    for (const { id } of ducts) bounds.expandByObject(find(all.object, 'connections', id))
    const [room] = building.rooms
    expect(bounds.min.y).toBeLessThan((room?.size.height_m ?? 0) - 0.1)
    expect(bounds.min.y).toBeGreaterThan(2)
    expect(bounds.max.y).toBeGreaterThan(3.3 + 2.8)
  })

  it('turns the lever of the shut-off valve when it is closed', () => {
    const { all } = build()
    const valve = all.get('shut-off-valve-1')
    if (!valve) throw new Error('The valve is missing')
    const lever = find(valve.object, 'valve', 'lever')
    valve.update({ number: () => undefined, isOn: () => true }, 0.1)
    expect(lever.rotation.z).toBeCloseTo(0)
    expect(valve.describe()).toBe('Heating shut-off valve: valve open')
    valve.update({ number: () => undefined, isOn: () => false }, 0.1)
    expect(Math.abs(lever.rotation.z)).toBeCloseTo(Math.PI / 2)
  })

  it('knows what is connected to a piece of equipment', () => {
    const { all } = build()
    const names = (id: string) =>
      all
        .connectedTo(id)
        .map(({ name }) => name)
        .sort()
    expect(names('ahu-1')).toEqual([
      'ahu-1',
      'ahu-1-cable',
      'electricity-supply-1',
      'exhaust-air-duct',
      'extract-air-duct',
      'heat-source-1',
      'heating-return-pipe',
      'heating-supply-pipe-2',
      'outdoor-air-duct',
      'shut-off-valve-1',
      'supply-air-duct',
    ])
    expect(names('room-unit-1')).toEqual([
      'electricity-supply-1',
      'room-unit-1',
      'room-unit-1-cable',
    ])
  })

  it('knows when the building has changed', () => {
    const { all } = build()
    expect(all.differsFrom(building)).toBe(false)
    expect(all.differsFrom(withSizes({ 'air-flow': 200 }))).toBe(true)
  })

  it('is not built again when someone only turns a switch', () => {
    const { all } = build()
    const withSetting = (value: number | boolean) => ({
      ...building,
      equipment: building.equipment.map((it, i) =>
        i === 0 ? { ...it, settings: { ...it.settings, own: { value, source: 'A test' } } } : it,
      ),
    })
    expect(all.differsFrom(withSetting(true))).toBe(false)
    expect(all.differsFrom(withSetting(false))).toBe(false)
    // The size of a part can come from a number.
    expect(all.differsFrom(withSetting(12))).toBe(true)
    const [first, ...others] = building.equipment
    if (!first) throw new Error('The building has no equipment')
    const renamed = { ...building, equipment: [{ ...first, name: 'Another name' }, ...others] }
    expect(all.differsFrom(renamed)).toBe(true)
  })
})

describe('the parts', () => {
  const request: PartRequest = {
    sizes: {},
    room: { length: 1.5, height: 0.46, width: 0.72 },
    flow: 1,
    byHand: false,
    doors: [],
  }

  it.each(Object.keys(PARTS) as PartName[])(
    '%s can stand alone, with all faces outwards',
    (name) => {
      for (const variant of [request, { ...request, flow: -1, byHand: true } as const]) {
        const part = partNamed(name)(variant, materials)
        part.show({ position: 0.5, status: 'running' }, 0.1)
        const size = sizeOf(part.object)
        expect(Math.min(size.x, size.y, size.z)).toBeGreaterThan(0.01)
        part.object.traverse((object) => {
          if (object instanceof Mesh) expect(inwards(object as Mesh)).toBeLessThan(0.002)
        })
      }
    },
  )

  it('says which names there are when it does not know one', () => {
    expect(() => partNamed('propeller')).toThrow(/"propeller".*fan/)
  })
})

/** The share of the triangles that look the other way than their normals. They are not drawn. */
function inwards({ geometry }: Mesh): number {
  const [position, normal] = [geometry.getAttribute('position'), geometry.getAttribute('normal')]
  const index = geometry.getIndex()
  const total = index?.count ?? position.count
  const at = (i: number) => index?.getX(i) ?? i
  let wrong = 0
  const [a, b, c, out] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()]
  for (let i = 0; i < total; i += 3) {
    a.fromBufferAttribute(position, at(i))
    b.fromBufferAttribute(position, at(i + 1)).sub(a)
    c.fromBufferAttribute(position, at(i + 2)).sub(a)
    const face = b.cross(c)
    if (face.length() < 1e-12) continue
    if (face.dot(out.fromBufferAttribute(normal, at(i))) < 0) wrong++
  }
  return wrong / (total / 3)
}

import { Box3, Mesh, MeshStandardNodeMaterial, type Object3D, Vector3 } from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import type { Model, Room, ServerMessage } from '../../src/shared/api'
import { createBuildingModel } from '../../src/renderer/building/building-view'
import {
  isInUse,
  outdoorTemperature,
  roomTemperature,
  snowInAir,
  snowOnGround,
} from '../../src/renderer/building/conditions'
import { type Block, blockOnStage, planOf } from '../../src/renderer/building/plan'
import { formatCelsius } from '../../src/renderer/building/room-labels'
import { barWidth } from '../../src/renderer/building/shell'
import type { MaterialName, Materials } from '../../src/renderer/scene/materials'
import { Store } from '../../src/renderer/state/store'
// As text, because the part of the page that is tested here has no Node to read files with.
import recording from '../fixtures/one-room.jsonl?raw'

/** Stands in for the library, which needs a browser to load its images. */
const materials = new Proxy({} as Materials, { get: () => new MeshStandardNodeMaterial() })

const store = new Store()
for (const line of recording.trimEnd().split('\n')) {
  const { at, received } = JSON.parse(line) as { at: number; received?: ServerMessage }
  if (received) store.receive(received, at)
}
const { building } = store
if (!building) throw new Error('The recording has no building')
const { model } = building
const [room] = model.rooms
if (!room) throw new Error('The recording has no room')

const withRoom = (changes: Partial<Room>): Model => ({
  ...model,
  rooms: [{ ...room, ...changes }],
})
const twiceAsWide = withRoom({ size: { ...room.size, width_m: room.size.width_m * 2 } })

const sizeOf = ({ from, to }: Block) => to.map((end, i) => end - (from[i] ?? 0))

/** The size on the stage of everything in the group that is made of these materials. */
function measure(group: Object3D, ...names: MaterialName[]): Vector3 {
  const bounds = new Box3()
  group.updateWorldMatrix(true, true)
  group.traverse((object) => {
    if (object instanceof Mesh && names.includes(object.name as MaterialName)) {
      bounds.expandByObject(object as Mesh, true)
    }
  })
  return bounds.getSize(new Vector3())
}

describe('the size of the room', () => {
  const one = createBuildingModel(planOf(model), materials)
  const two = createBuildingModel(planOf(twiceAsWide), materials)
  // The walls at both ends are as thick as before.
  const ends = 2 * 0.096

  it('gives the floor its width and depth', () => {
    const floor = measure(one.shell.shell, 'oak')
    expect(floor.x).toBeCloseTo(room.size.width_m)
    expect(floor.z).toBeCloseTo(room.size.depth_m)
  })

  it('makes the floor twice as wide when the room is', () => {
    const [before, after] = [measure(one.shell.shell, 'oak'), measure(two.shell.shell, 'oak')]
    expect(after.x).toBeCloseTo(2 * before.x)
    expect(after.z).toBeCloseTo(before.z)
  })

  it('makes the walls twice as wide when the room is, and no higher', () => {
    const [before, after] = [measure(one.shell.shell, 'wall'), measure(two.shell.shell, 'wall')]
    expect(before.x - ends).toBeCloseTo(room.size.width_m)
    expect(after.x - ends).toBeCloseTo(2 * (before.x - ends))
    expect(after.y).toBeCloseTo(before.y)
    const [front, wideFront] = [measure(one.shell.front, 'wall'), measure(two.shell.front, 'wall')]
    expect(wideFront.x - ends).toBeCloseTo(2 * (front.x - ends))
    expect(front.y).toBeCloseTo(room.size.height_m)
  })

  it('makes a wall as thick as its layers', () => {
    const { walls } = planOf(model).rooms[0] ?? {}
    expect(walls?.back?.thickness).toBeCloseTo(0.283)
    expect(walls?.front?.thickness).toBeCloseTo(0.096)
  })
})

describe('the plan', () => {
  it('stands on the stage where the building file says', () => {
    const { rooms, turns } = planOf(model)
    const inside = blockOnStage(rooms[0]?.inside ?? { from: [0, 0, 0], to: [0, 0, 0] }, turns)
    // x is to the east, y up and z to the south.
    expect(inside).toEqual({ from: [0, 0, -8], to: [12.5, 3, 0] })
  })

  it('is cut open opposite the windows, whatever side they are on', () => {
    const { sides, size } = room
    const turned: Room[] = [
      room,
      { ...room, sides: { ...sides, south: sides.north, north: sides.south } },
      {
        ...room,
        size: { ...size, width_m: size.depth_m, depth_m: size.width_m },
        sides: { ...sides, south: sides.north, west: sides.south },
      },
      {
        ...room,
        size: { ...size, width_m: size.depth_m, depth_m: size.width_m },
        sides: { ...sides, south: sides.north, east: sides.south },
      },
    ]
    for (const it of turned) {
      const [plan] = planOf(withRoom(it)).rooms
      expect(plan?.walls.back?.openings).toHaveLength(5)
      expect(plan?.walls.front?.openings).toEqual([])
      expect(sizeOf(plan?.inside ?? { from: [0, 0, 0], to: [0, 0, 0] })).toEqual([12.5, 3, 8])
    }
  })

  it('puts each window where the file has it, seen from the open side', () => {
    const [plan] = planOf(model).rooms
    const windows = plan?.walls.back?.openings.toSorted((a, b) => b.to - a.to) ?? []
    // The view is from the north, so the west end is on the right.
    expect(windows.map(({ to }) => (plan?.inside.to[0] ?? 0) - to)).toEqual(
      [0.25, 2.7, 5.15, 7.6, 10.05].map((offset) => expect.closeTo(offset) as number),
    )
    expect(windows[0]).toMatchObject({ sill: 0.9, head: 2.5, frameShare: 0.25 })
  })

  it('draws a wall between two rooms only once', () => {
    const next: Room = {
      ...room,
      id: 'room-2',
      position: { ...room.position, x_m: 12.6 },
      sides: { ...room.sides, west: { construction: 'inner-wall', faces: { room: 'room-1' } } },
    }
    const { rooms } = planOf({ ...model, rooms: [room, next] })
    // The west is on the right in the view from the north.
    expect(rooms[0]?.walls.left).not.toBeNull()
    expect(rooms[1]?.walls.right).toBeNull()
  })

  it('has as many people as the room is planned for', () => {
    expect(planOf(model).rooms[0]?.people).toBe(5)
    expect(planOf(twiceAsWide).rooms[0]?.people).toBe(10)
  })
})

describe('the plant space', () => {
  const outside = model.equipment.filter((it) => it.room === undefined)

  it('is on the roof, around all equipment that stands in no room', () => {
    const { plant, outline, turns } = planOf(model)
    if (!plant) throw new Error('There is no plant space')
    expect(plant.from[1]).toBeGreaterThanOrEqual(outline.to[1])
    const { from, to } = blockOnStage(plant, turns)
    expect(outside).toHaveLength(3)
    for (const { position } of outside) {
      expect(position.x_m - from[0]).toBeGreaterThan(1)
      expect(to[0] - position.x_m).toBeGreaterThan(1)
      expect(-position.y_m - from[2]).toBeGreaterThan(1)
      expect(to[2] + position.y_m).toBeGreaterThan(1)
    }
    for (const axis of [0, 2] as const) {
      expect(plant.from[axis]).toBeGreaterThan(outline.from[axis])
      expect(plant.to[axis]).toBeLessThan(outline.to[axis])
    }
  })

  it('stands beside the room when the equipment does, and not in it', () => {
    const beside = model.equipment.map((it) =>
      it.room === undefined ? { ...it, position: { x_m: 14, y_m: 4, z_m: 0 } } : it,
    )
    const { plant, outline } = planOf({ ...model, equipment: beside })
    if (!plant) throw new Error('There is no plant space')
    // East is to the left in the view from the north.
    expect(plant.to[0]).toBeLessThanOrEqual(outline.from[0])
    expect(plant.from[1]).toBe(0)
  })

  it('is not there when no equipment needs it', () => {
    const equipment = model.equipment.filter((it) => it.room !== undefined)
    expect(planOf({ ...model, equipment }).plant).toBeNull()
  })
})

describe('the frame of a window', () => {
  it('takes the share of the window that the file says', () => {
    const bar = barWidth(2.2, 1.6, 2, 0.25)
    expect(bar).toBeGreaterThan(0)
    expect((2.2 - 3 * bar) * (1.6 - 2 * bar)).toBeCloseTo(0.75 * 2.2 * 1.6)
  })
})

describe('the conditions', () => {
  it('has the lamps on while people work', () => {
    expect(isInUse('2026-01-12T06:59:59')).toBe(false)
    expect(isInUse('2026-01-12T07:00:00')).toBe(true)
    expect(isInUse('2026-01-16T18:59:59.500')).toBe(true)
    expect(isInUse('2026-01-16T19:00:00')).toBe(false)
    // A Saturday and a Sunday
    expect(isInUse('2026-01-17T12:00:00')).toBe(false)
    expect(isInUse('2026-01-18T12:00:00')).toBe(false)
  })

  it('has snow only when it is cold', () => {
    expect([snowOnGround(-10), snowInAir(-10)]).toEqual([1, 1])
    expect([snowOnGround(8), snowInAir(8)]).toEqual([0, 0])
    expect(snowInAir(0)).toBeGreaterThan(0)
  })

  it('reads the temperatures from the state of the core', () => {
    expect(outdoorTemperature(building)).toBe(-10)
    const measured = building.points.get('room-unit-1/room-temperature')?.true_value
    expect(roomTemperature(building, 'room-1')).toBe(measured)
    expect(roomTemperature(building, 'another-room')).toBeUndefined()
  })

  it('shows them with one decimal', () => {
    expect(formatCelsius(21.04)).toBe('21.0 °C')
    expect(formatCelsius(-3.26)).toBe('−3.3 °C')
    expect(formatCelsius(-0.01)).toBe('0.0 °C')
  })
})

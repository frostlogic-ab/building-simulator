import {
  Box3,
  type BufferAttribute,
  InstancedMesh,
  Matrix4,
  Mesh,
  MeshStandardNodeMaterial,
  type Object3D,
  Vector3,
} from 'three/webgpu'
import { describe, expect, it, vi } from 'vitest'
import connectionsFile from '../../../templates/office/connections.json'
import constructionsFile from '../../../templates/office/constructions.json'
import equipmentFile from '../../../templates/office/equipment.json'
import roomsFile from '../../../templates/office/rooms.json'
import {
  BuildingView,
  createBuildingModel,
  litRoomsOf,
} from '../../src/renderer/building/building-view'
import { roomTemperature } from '../../src/renderer/building/conditions'
import {
  type Block,
  floorsOf,
  footprintsOf,
  levelAt,
  type Plan,
  planOf,
} from '../../src/renderer/building/plan'
import { FURNITURE_SETS } from '../../src/renderer/building/rooms'
import { Crowd } from '../../src/renderer/people/crowd'
import { viewpointIn } from '../../src/renderer/scene/daylight'
import { Fades } from '../../src/renderer/scene/fade'
import { type MaterialName, type Materials, paintNameAt } from '../../src/renderer/scene/materials'
import type { Content, Stage } from '../../src/renderer/scene/stage'
import { Store } from '../../src/renderer/state/store'
import { View } from '../../src/renderer/ui/view'
import type { Model, Room, ServerMessage, Side } from '../../src/shared/api'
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
const [first] = model.rooms
if (!first) throw new Error('The recording has no room')

const facing = (side: Side, room: string): Side => ({
  construction: side.construction,
  faces: { room },
})

/** The room of the fixture with others to the west of it, each 12.6 m further. */
function rowOf(count: number, changes: Partial<Room> = {}): Model {
  const rooms = Array.from({ length: count }, (_, i): Room => {
    const { sides, position } = first as Room
    const west = i < count - 1 ? facing(sides.east, `room-${String(i + 2)}`) : sides.west
    const east = i > 0 ? facing(sides.west, `room-${String(i)}`) : sides.east
    return {
      ...(first as Room),
      id: `room-${String(i + 1)}`,
      position: { ...position, x_m: -12.6 * i },
      sides: { ...sides, east, west },
      ...(i === count - 1 && count > 1 ? changes : {}),
    }
  })
  return { ...model, rooms }
}

const office: Model = {
  ...model,
  ...(constructionsFile as unknown as Pick<Model, 'constructions' | 'window_types'>),
  rooms: roomsFile.rooms as unknown as Room[],
  stairs: roomsFile.stairs,
  equipment: equipmentFile.equipment as unknown as Model['equipment'],
  connections: connectionsFile.connections as unknown as Model['connections'],
}

/** The office as if the file described nothing on the ground. */
const withoutGroundFloor: Model = {
  ...office,
  rooms: office.rooms.filter(({ position }) => position.z_m !== 0),
}

/** The office as if the file described nothing to the west of the restaurant. */
const withoutReception: Model = {
  ...office,
  rooms: office.rooms.filter(({ id }) => id !== 'reception'),
}

const build = (it: Model) => {
  const plan = planOf(it)
  return createBuildingModel(plan, materials, footprintsOf(it, plan.turns))
}

/** The corners of everything in the group that is in the block, by the name of the material. */
function namesIn(group: Object3D | undefined, { from, to }: Block): Set<MaterialName> {
  const box = new Box3(new Vector3(...from), new Vector3(...to)).expandByScalar(0.001)
  const names = new Set<MaterialName>()
  group?.traverse((object) => {
    // The glass that a mesh can fade to has the same shape.
    if (!(object instanceof Mesh) || object.userData['twin']) return
    const mesh = object as Mesh
    const position = mesh.geometry.getAttribute('position')
    const places = mesh instanceof InstancedMesh ? mesh.count : 1
    const [place, corner] = [new Matrix4(), new Vector3()]
    for (let k = 0; k < places; k++) {
      if (mesh instanceof InstancedMesh) mesh.getMatrixAt(k, place)
      for (let i = 0; i < position.count; i++) {
        corner.fromBufferAttribute(position, i).applyMatrix4(place)
        if (!box.containsPoint(corner)) continue
        // In a mesh of several plain colours, each corner knows its own.
        const { geometry } = mesh as Mesh
        const { paint } = geometry.attributes as Record<string, BufferAttribute | undefined>
        names.add((paint ? paintNameAt(paint.getX(i)) : mesh.name) as MaterialName)
        if (!paint) break
      }
    }
  })
  return names
}

/** The meshes in a group, each of which is drawn on its own. */
function drawsIn(group: Object3D | undefined): number {
  let count = 0
  group?.traverse((object) => {
    if (object instanceof Mesh) count += 1
  })
  return count
}

const roomIn = (plan: Plan, id: string) => {
  const room = plan.rooms.find((it) => it.id === id)
  if (!room) throw new Error(`The plan has no ${id}`)
  return room
}

/** The part of a room that is so far away from its walls, or with a number below 0 also those. */
const away = ({ from, to }: Block, metres: number): Block => ({
  from: [from[0] + metres, from[1], from[2] + metres],
  to: [to[0] - metres, to[1], to[2] - metres],
})

describe('a room that is added to the building file', () => {
  const plan = planOf(rowOf(3))
  const before = build(rowOf(2))
  const after = build(rowOf(3))
  const third = roomIn(plan, 'room-3')

  it('shows up with a floor, walls and furniture', () => {
    // Without what lies against the walls, because leaves in the next room may touch them.
    const inside = away(third.inside, 0.35)
    const [storey, old] = [after.storeys[0], before.storeys[0]]
    expect(namesIn(old?.shell, inside)).toEqual(new Set())
    expect(namesIn(old?.furnished?.furniture, inside)).toEqual(new Set())
    expect(namesIn(storey?.shell, away(third.inside, -0.3))).toContain('wall')
    expect(namesIn(storey?.shell, third.inside)).toContain('oak')
    // Desks, chairs and plants
    const furniture = namesIn(storey?.furnished?.furniture, inside)
    expect([...furniture]).toEqual(expect.arrayContaining(['oak', 'steel', 'leaf']))
    const crowd = storey?.furnished?.crowd
    crowd?.show((id) => (id === 'room-3' ? 5 : 0))
    expect(namesIn(crowd?.object, inside)).toContain('person')
    expect(namesIn(storey?.furnished?.lights, inside)).toContain('lamp')
  })

  it('has one wall to its neighbour, with a door in it', () => {
    const { walls } = third
    const between = [walls.left, walls.right].filter((it) => it === null)
    expect(between).toHaveLength(1)
    const second = roomIn(plan, 'room-2')
    expect([second.walls.left, second.walls.right].filter((it) => it?.door)).toHaveLength(1)
  })

  it('costs no more to draw than the ones before it', () => {
    const draws = (it: typeof after) => drawsIn(it.storeys[0]?.furnished?.furniture)
    expect(draws(build(rowOf(12)))).toBeLessThanOrEqual(draws(build(rowOf(4))))
  })
})

describe('the furniture', () => {
  const furnitureOf = (use: string) => {
    const it = rowOf(2, { use })
    return build(it).storeys[0]?.furnished
  }
  const inside = away(roomIn(planOf(rowOf(2)), 'room-2').inside, 0.35)

  it('follows the use of the room', () => {
    const all = Object.keys(FURNITURE_SETS).map((use) =>
      [...namesIn(furnitureOf(use)?.furniture, inside)].sort().join(),
    )
    expect(all.length).toBeGreaterThanOrEqual(5)
    expect(new Set(all).size).toBe(all.length)
    // It builds a room for every use, which takes long on a computer that is busy.
  }, 20_000)

  it('leaves a room empty when nobody has made a set for its use, except for the lamps', () => {
    const furnished = furnitureOf('observatory')
    expect(namesIn(furnished?.crowd.object, inside)).toEqual(new Set())
    expect(namesIn(furnished?.furniture, inside)).toEqual(new Set(['black']))
    expect(namesIn(furnished?.lights, inside)).toEqual(new Set(['lamp']))
  })

  it.each(Object.keys(FURNITURE_SETS))(
    'of the use "%s" stays in the room, whatever its size',
    (use) => {
      for (const [width_m, depth_m] of [
        [2, 2],
        [3, 9],
        [9, 3],
        [30, 25],
      ] as const) {
        const it: Model = {
          ...model,
          rooms: [{ ...first, use, size: { width_m, depth_m, height_m: 3 } }],
        }
        const { from, to } = planOf(it).rooms[0]?.inside ?? { from: [0, 0, 0], to: [0, 0, 0] }
        const furnished = build(it).storeys[0]?.furnished
        const bounds = new Box3()
        for (const group of [furnished?.furniture, furnished?.lights]) {
          if (group) bounds.expandByObject(group)
        }
        // Leaves may touch a wall.
        const room = new Box3(new Vector3(...from), new Vector3(...to)).expandByScalar(0.35)
        expect(
          room.containsBox(bounds),
          `${use} in ${String(width_m)} x ${String(depth_m)} m`,
        ).toBe(true)
      }
    },
  )
})

describe('the office', () => {
  const plan = planOf(office)
  const built = build(office)

  it('has the floors that its rooms are on, by the name that people give them', () => {
    expect(plan.floors.map(({ name }) => name)).toEqual([
      'Basement',
      'Floor 1',
      'Floor 2',
      'Floor 3',
      // The fan room on the roof
      'Floor 4',
    ])
    expect(plan.rooms.map(({ name, level }) => [name, level])).toEqual([
      ['District heating room', 0],
      ['Open office 2', 2],
      ['Meeting room', 2],
      ['Quiet room', 2],
      ['Server room', 2],
      ['Electrical room', 0],
      ['Water room', 0],
      ['Restaurant', 1],
      ['Kitchen', 1],
      ['Cold room', 1],
      ['Freezer room', 1],
      ['Cooling plant', 0],
      ['Reception', 1],
      ['Open office 3', 3],
      ['Boardroom', 3],
      ['Project studio', 3],
      ['Fan room', 4],
    ])
    expect(levelAt(plan.floors, -3.6)).toBe(0)
    expect(levelAt(plan.floors, 1.5)).toBe(1)
    expect(levelAt(plan.floors, 5)).toBe(2)
    expect(levelAt(plan.floors, 8)).toBe(3)
    expect(levelAt(plan.floors, 11.1)).toBe(4)
  })

  it('is cut open where all rooms of a floor can be seen beside each other', () => {
    expect(plan.turns).toBe(0)
    expect(plan.rooms.filter(({ isBehind }) => isBehind)).toEqual([])
  })

  it('stands on the ground, also where the file describes nothing under a room', () => {
    const { hollows } = planOf(withoutGroundFloor)
    expect(hollows).toHaveLength(4)
    for (const { inside } of hollows) {
      expect(inside.from[1]).toBe(0)
      expect(inside.to[1]).toBeCloseTo(3.338, 2)
    }
  })

  it('fills the ground floor beside the rooms that the file describes there', () => {
    expect(plan.hollows).toEqual([])
    // The restaurant is under the rest of the open office.
    const { hollows } = planOf(withoutReception)
    expect(hollows).toHaveLength(1)
    const [hollow] = hollows
    expect(hollow?.inside.from[0]).toBeCloseTo(0)
    expect(hollow?.inside.to[0]).toBeCloseTo(9.1)
    expect(hollow?.walls.left?.isFacade).toBe(true)
    expect(hollow?.walls.right).toBeNull()
    const windows = hollow?.walls.front?.openings ?? []
    expect(windows.length).toBeGreaterThan(0)
    for (const { to } of windows) expect(to).toBeLessThan(9.1)
    // So the doors into the building have a wall to be in.
    const shell: Model['shell'] = {
      front: 'walls',
      roof: { shape: 'flat', cover: 'gravel', parapet_m: 0.3 },
      entrance: { side: 'west', offset_m: 1.4, width_m: 9.2 },
    }
    expect(planOf({ ...withoutReception, shell }).exterior.entrance?.side).toBe('left')
  })

  it('has the door of a cold room where the file says it is', () => {
    const door = roomIn(plan, 'cold-room').doors.left
    // 6.2 m from the south end of the wall, and the plan has the south in front, at zero.
    expect(door?.to).toBeCloseTo(-6.2)
    expect(door?.from).toBeCloseTo(-7.15)
    expect(door?.head).toBeCloseTo(2.1)
    expect(roomIn(plan, 'kitchen').doors.right).toEqual(door)
  })

  it('has walls of concrete in the ground, without the soil behind them', () => {
    const { walls, floor } = roomIn(plan, 'district-heating-room')
    expect(walls.left).toMatchObject({
      inside: 'concrete',
      thickness: expect.closeTo(0.4) as number,
    })
    expect(floor.thickness).toBeCloseTo(0.3)
  })

  it('has no furniture in the stairs', () => {
    const [core] = plan.stairs
    if (!core) throw new Error('The office has no stairs')
    const [, , storey] = built.storeys
    expect(storey?.base).toBe(3.6)
    const inner: Block = {
      from: [core.from[0] + 0.3, core.from[1], core.from[2] + 0.3],
      to: [core.to[0] - 0.3, core.to[1], core.to[2] - 0.3],
    }
    expect(namesIn(storey?.shell, core)).toContain('plank')
    expect(namesIn(storey?.furnished?.furniture, inner)).toEqual(new Set())
  })

  it.each([
    ['3.4 m wide, with a door to the stairs and one to the lift', 3.4, ['dark', 'steel']],
    ['1.7 m wide, with one door', 1.7, ['dark']],
    ['0.5 m wide, with no door in front', 0.5, []],
  ])('has stairs %s, all within its walls', (_, width_m, doors) => {
    const [core] = office.stairs ?? []
    if (!core) throw new Error('The office has no stairs')
    const it: Model = { ...office, stairs: [{ ...core, size: { ...core.size, width_m } }] }
    const { from, to } = planOf(it).stairs[0] ?? { from: [0, 0, 0], to: [0, 0, 0] }
    const { shell } = build(it).storeys.find(({ base }) => base === 3.6) ?? {}
    // The thin layer in front of the core, further to both sides than the core is.
    const front = (left: number, right: number): Block => ({
      from: [left, 3.7, to[2] + 0.003],
      to: [right, 6, to[2] + 0.05],
    })
    const isDoor = (name: MaterialName) => name === 'dark' || name === 'steel'
    expect([...namesIn(shell, front(from[0], to[0]))].filter(isDoor).sort()).toEqual(doors)
    for (const beside of [front(from[0] - 1, from[0] - 0.01), front(to[0] + 0.01, to[0] + 1)]) {
      expect([...namesIn(shell, beside)].filter(isDoor)).toEqual([])
    }
  })

  it('has no house around a weather station or a dry cooler, but a mast under the first', () => {
    expect(plan.plant).toBeNull()
    // It stands on the roof, and gets a mast when it is higher.
    expect(plan.masts).toEqual([])
    const higher = office.equipment.map((it) =>
      it.type === 'weather-station' ? { ...it, position: { ...it.position, z_m: 13 } } : it,
    )
    const { masts } = planOf({ ...office, equipment: higher })
    expect(masts).toHaveLength(1)
    expect(masts[0]?.to[1]).toBeCloseTo(13)
  })

  it('is cut right above the walls of a floor, and below what lies on them', () => {
    for (const { cut, shell, lid } of built.storeys) {
      const walls = new Box3().setFromObject(shell)
      expect(walls.max.y).toBeLessThanOrEqual(cut)
      expect(walls.max.y).toBeGreaterThan(cut - 0.02)
      if (lid.children.length > 0) {
        expect(new Box3().setFromObject(lid).max.y).toBeGreaterThan(cut)
      }
    }
  })
})

describe('the names of the floors', () => {
  const names = (...heights: [base: number, height: number][]) =>
    floorsOf(
      heights.map(([z_m, height_m]) => ({
        position: { x_m: 0, y_m: 0, z_m },
        size: { width_m: 5, depth_m: 5, height_m },
      })),
    ).map(({ name }) => name)

  it('count from the ground, up and down', () => {
    expect(names([0, 3.3], [3.6, 3.3], [7.2, 3.3])).toEqual(['Floor 1', 'Floor 2', 'Floor 3'])
    expect(names([-7.2, 3.3], [-3.6, 3.3], [0, 3.3])).toEqual(['Basement 2', 'Basement', 'Floor 1'])
  })

  it('skip a floor that is not described', () => {
    expect(names([0, 3.3], [7.2, 3.3])).toEqual(['Floor 1', 'Floor 3'])
  })

  it('are one for rooms that are almost as high as each other', () => {
    expect(names([0, 3.3], [0.4, 2.6], [4.4, 3])).toEqual(['Floor 1', 'Floor 2'])
  })
})

describe('a room behind another one', () => {
  // To the south of the first one, where the windows are. It is seen from the north.
  const { sides, position, size } = first
  const [front, ...others] = rowOf(3).rooms
  if (!front) throw new Error('There is no room')
  const behind: Room = {
    ...first,
    id: 'behind',
    position: { ...position, y_m: position.y_m - size.depth_m - 0.1 },
    sides: { ...sides, north: facing(sides.north, first.id) },
  }
  const plan = planOf({
    ...model,
    rooms: [
      { ...front, sides: { ...front.sides, south: facing(sides.north, 'behind') } },
      ...others,
      behind,
    ],
  })

  it('is told apart, so that it can be shown from above', () => {
    expect(plan.rooms.map(({ isBehind }) => isBehind)).toEqual([false, false, false, true])
  })

  it('keeps the wall between them when the front is open', () => {
    const [storey] = createBuildingModel(plan, materials).storeys
    const { inside } = roomIn(plan, 'room-1')
    const wall: Block = {
      from: [inside.from[0], inside.from[1], inside.from[2] - 0.11],
      to: [inside.to[0], inside.to[1], inside.from[2] - 0.01],
    }
    expect(namesIn(storey?.shell, wall)).toContain('wall')
    expect(namesIn(storey?.front, wall)).toEqual(new Set())
  })
})

describe('the temperature of a room', () => {
  it('is what the core tells, also when no device measures it', () => {
    const told = { ...building, roomTemperatures: new Map([['server-room', 22.4]]) }
    expect(roomTemperature(told, 'server-room')).toBe(22.4)
    expect(roomTemperature(building, 'server-room')).toBeUndefined()
  })
})

describe('what the user has cut away', () => {
  it('is told to all who listen, once for each change', () => {
    const view = new View()
    let changes = 0
    view.subscribe(() => (changes += 1))
    view.topFloor = 1
    view.topFloor = 1
    view.isFrontClosed = true
    expect([view.topFloor, view.isFrontClosed, changes]).toEqual([1, true, 2])
  })
})

describe('the light in the rooms', () => {
  const plan = planOf(office)
  const lit = litRoomsOf(plan)
  const light = (id: string) => lit[plan.rooms.findIndex((room) => room.id === id)]

  it('comes from a photo in a room with daylight, not in the larger empty storey under it', () => {
    // Up to floor 2 only, because the open office above it is larger than what is empty.
    const rooms = withoutGroundFloor.rooms.filter(({ position }) => position.z_m < 7)
    const plan = planOf({ ...withoutGroundFloor, rooms })
    const lit = litRoomsOf(plan)
    const light = (id: string) => lit[plan.rooms.findIndex((room) => room.id === id)]
    const area = ({ from, to }: Block) => (to[0] - from[0]) * (to[2] - from[2])
    const { inside } = roomIn(plan, 'open-office-2')
    expect(Math.max(...plan.hollows.map((it) => area(it.inside)))).toBeGreaterThan(area(inside))
    const viewpoint = viewpointIn(lit)
    if (!viewpoint) throw new Error('No photo is taken')
    expect(light('open-office-2')?.inside.containsPoint(viewpoint)).toBe(true)
  })

  it('is taken elsewhere only when no room has daylight', () => {
    const plantRoom = light('district-heating-room')
    const dim = lit.filter(({ lamps }) => lamps === 'dim')
    if (!plantRoom) throw new Error('The office has no plant room')
    const viewpoint = viewpointIn([...dim, plantRoom])
    expect(viewpoint && plantRoom.inside.containsPoint(viewpoint)).toBe(true)
    expect(viewpointIn(dim)).toBeNull()
  })

  it('comes in through outer walls only, whichever room is first in the file', () => {
    // South, east, north, west. Five windows to the south and the north, and four to the west.
    const shares = [5 / 14, 0, 5 / 14, 4 / 14].map((it) => expect.closeTo(it) as number)
    expect(light('open-office-2')?.windows).toEqual(shares)
    // It has glass to the rooms on both sides.
    expect(light('meeting-room')?.windows).toEqual([0.5, 0, 0.5, 0])
    expect(light('district-heating-room')?.windows).toEqual([0, 0, 0, 0])
  })
})

describe('furniture against a wall', () => {
  it('stands in front of no door, also when the next room draws the wall', () => {
    const [near, far] = rowOf(2).rooms
    if (!near || !far) throw new Error('There are not two rooms')
    const size = { ...first.size, depth_m: 5 }
    // The room on the right in the picture comes first in the file.
    const it: Model = {
      ...model,
      equipment: [],
      rooms: [
        { ...far, size },
        { ...near, size, use: 'quiet-room' },
      ],
    }
    const quiet = roomIn(planOf(it), near.id)
    expect(quiet.walls.right).toBeNull()
    const door = quiet.doors.right
    if (!door) throw new Error('There is no door to the next room')
    const { to } = quiet.inside
    const inFront: Block = { from: [to[0] - 0.4, 0.05, door.from], to: [to[0], 2.1, door.to] }
    expect(namesIn(build(it).storeys[0]?.furnished?.furniture, inFront)).toEqual(new Set())
  })
})

describe('the building on the stage', () => {
  /** Shows a building with everything but a renderer. */
  function show(it: Model) {
    if (!building) throw new Error('The recording has no building')
    const fades = new Fades(() => true)
    let frame: (seconds: number) => void = () => undefined
    let content: Content | undefined
    let times = 0
    const nothing = () => undefined
    let cut: () => void = nothing
    const refreshShadow = vi.fn()
    const stage = {
      fades,
      rig: { flyTo: nothing, camera: { position: new Vector3(0, 10, 40) } },
      onFrame: (listener: typeof frame) => {
        frame = listener
        return nothing
      },
      onCut: (listener: typeof cut) => {
        cut = listener
        return nothing
      },
      lessMotion: true,
      show: (shown: Content) => {
        content = shown
        times += 1
      },
      setSky: nothing,
      setLamps: nothing,
      setSkyDim: nothing,
      refreshLight: nothing,
      refreshShadow,
    } as unknown as Stage
    const view = new BuildingView(stage, materials)
    view.update({ ...building, model: it })
    /** The materials that are in the picture in this part of the building. */
    const seenIn = (block: Block) => {
      fades.tick(1)
      frame(0.1)
      const [turned] = content?.object.children ?? []
      const names = new Set<MaterialName>()
      turned?.traverse((object) => {
        const isDrawn = object.layers.isEnabled(0) && object.parent?.visible !== false
        if (!(object instanceof Mesh) || object.userData['twin'] || !isDrawn) return
        for (const name of namesIn(object, block)) names.add(name)
      })
      return names
    }
    const update = (next: Model) => {
      view.update({ ...building, model: next })
      return times
    }
    /** The meshes of everyone who sits or stands, that are in the picture in a frame of so many seconds. */
    const figuresIn = (seconds: number) => {
      frame(seconds)
      const figures: Object3D[] = []
      content?.object.traverseVisible((it) => {
        if (it.name === 'person' && it.castShadow) figures.push(it)
      })
      return figures.length
    }
    return {
      view,
      stage,
      seenIn,
      update,
      figuresIn,
      frame: (seconds: number) => {
        frame(seconds)
      },
      cut: () => {
        cut()
      },
      refreshShadow,
    }
  }

  it('is not built again when equipment is put against the wall with the door', () => {
    const { update } = show(model)
    const [room] = planOf(model).rooms
    const [side, door] = Object.entries(room?.doors ?? {})[0] ?? []
    if (!room || !door) throw new Error('The room has no door')
    // The view is from the north, so the west is on the right, and what is closer is further north.
    const { x_m } = first.position
    const at = { x_m: side === 'right' ? x_m + 0.2 : x_m + first.size.width_m - 0.2, z_m: 0 }
    const [example] = model.equipment
    if (!example) throw new Error('The building has no equipment')
    const heater = { ...example, id: 'heater', type: 'electric-heater', room: first.id }
    const position = { ...at, y_m: (door.from + door.to) / 2 }
    const next = { ...model, equipment: [...model.equipment, { ...heater, position }] }
    expect(planOf(next).rooms[0]?.doors).not.toEqual(room.doors)
    expect(update(next)).toBe(1)
    // Another size does build it again.
    const size = { ...first.size, width_m: 9 }
    expect(update({ ...next, rooms: [{ ...first, size }] })).toBe(2)
  })

  it('has its front wall only when the user closes it', () => {
    const { view, seenIn } = show(office)
    const { inside, walls } = roomIn(planOf(office), 'open-office-2')
    const { from, to } = inside
    const thick = walls.front?.thickness ?? 0
    // Only the wall: not the dark ends of the walls and the floors beside it.
    const front: Block = {
      from: [from[0] + 0.1, from[1] + 0.1, to[2] + 0.03],
      to: [to[0] - 0.1, to[1] - 0.1, to[2] + thick],
    }
    expect(seenIn(front)).not.toContain('concrete')
    view.setFrontClosed(true)
    expect([...seenIn(front)]).toEqual(expect.arrayContaining(['concrete', 'frame', 'glass']))
    view.setFrontClosed(false)
    expect(seenIn(front)).not.toContain('concrete')
  })

  it('loses its roof and the floors above the one that is cut open, and gets them back', () => {
    const { view, seenIn } = show(office)
    const plan = planOf(office)
    const { from, to } = roomIn(plan, 'open-office-2').inside
    const lid: Block = { from: [from[0], to[1], from[2]], to: [to[0], to[1] + 0.2, to[2]] }
    const room: Block = { from, to }
    expect(seenIn(lid)).toContain('concrete')
    view.setTopFloor(2)
    expect(seenIn(lid)).not.toContain('concrete')
    expect(seenIn(room)).toContain('steel')
    view.setTopFloor(0)
    expect(seenIn(room)).toEqual(new Set())
    expect(seenIn(roomIn(plan, 'district-heating-room').inside)).toContain('galvanised')
    view.setTopFloor(null)
    expect(seenIn(lid)).toContain('concrete')
    expect(seenIn(room)).toContain('steel')
  })

  it('keeps a plant space beside it when it is cut open, but not one on its roof', () => {
    const withPlantAt = (position: { x_m: number; y_m: number; z_m: number }): Model => ({
      ...model,
      equipment: model.equipment.map((it) => (it.room === undefined ? { ...it, position } : it)),
    })
    for (const [it, isLeft] of [
      [withPlantAt({ x_m: 6, y_m: 14, z_m: 0 }), true],
      [model, false],
    ] as const) {
      const { plant } = planOf(it)
      if (!plant) throw new Error('There is no plant space')
      const { view, seenIn } = show(it)
      // With its walls, roof and lamps
      const house = away(plant, -0.3)
      const all: Block = { from: house.from, to: [house.to[0], house.to[1] + 0.3, house.to[2]] }
      const parts = ['plank', 'screed', 'lamp', 'frame']
      expect([...seenIn(all)]).toEqual(expect.arrayContaining(parts))
      view.setTopFloor(0)
      const left = seenIn(all)
      expect(parts.filter((name) => left.has(name as MaterialName))).toEqual(isLeft ? parts : [])
    }
  })

  it('leaves out small things from far away, and none in a film', () => {
    const { stage, seenIn } = show(office)
    const { inside } = roomIn(planOf(office), 'meeting-room')
    // Laptops are the only things of aluminium at this height.
    const onTables: Block = {
      from: [inside.from[0], inside.from[1] + 0.76, inside.from[2]],
      to: [inside.to[0], inside.from[1] + 0.8, inside.to[2]],
    }
    expect(seenIn(onTables)).not.toContain('aluminium')
    Object.assign(stage, { isFilmQuality: true })
    expect(seenIn(onTables)).toContain('aluminium')
  })

  it('draws everyone once, also in the first frame of a film, which takes no time', () => {
    const { stage, figuresIn } = show(office)
    const once = figuresIn(0.1)
    expect(once).toBeGreaterThan(0)
    expect(figuresIn(0)).toBe(once)
    Object.assign(stage, { isFilmQuality: true })
    expect(figuresIn(0)).toBe(once)
    // Only for the shaders, both the near and the far figures are there.
    Object.assign(stage, { isMakingShaders: true })
    expect(figuresIn(0)).toBe(2 * once)
  })

  it('draws the shadows again when a cut or a move brings someone back from a walk', () => {
    const { view, stage, frame, cut, refreshShadow } = show(office)
    Object.assign(stage, { lessMotion: false })
    const peopleInRooms = new Map([['open-office-2', 8]])
    const running = { ...building, mode: { type: 'live' } as const, peopleInRooms }
    view.update({ ...running, model: office })
    /** Lets time pass until someone has left their chair. */
    const letWalk = () => {
      refreshShadow.mockClear()
      for (let i = 0; i < 100 && refreshShadow.mock.calls.length === 0; i++) frame(0.1)
      expect(refreshShadow).toHaveBeenCalledTimes(1)
      refreshShadow.mockClear()
    }

    letWalk()
    cut()
    expect(refreshShadow).toHaveBeenCalledTimes(1)
    refreshShadow.mockClear()
    // Everyone is in their place already.
    cut()
    expect(refreshShadow).not.toHaveBeenCalled()

    letWalk()
    const equipment = office.equipment.map((it) =>
      it.type === 'chiller'
        ? { ...it, position: { ...it.position, y_m: it.position.y_m - 1 } }
        : it,
    )
    view.update({ ...running, model: { ...office, equipment } })
    // Only the floor with the walk has someone to bring back.
    expect(refreshShadow).toHaveBeenCalledTimes(1)
  })

  it('lets people go on with their walk until equipment stands somewhere else', () => {
    const setEquipment = vi.spyOn(Crowd.prototype, 'setEquipment')
    const { update } = show(office)
    const change = (index: number, changes: Partial<Model['equipment'][number]>): Model => ({
      ...office,
      equipment: office.equipment.map((it, i) => (i === index ? { ...it, ...changes } : it)),
    })
    const index = office.equipment.findIndex(({ type }) => type === 'chiller')
    const chiller = office.equipment[index]
    if (!chiller) throw new Error('The office has no chiller')
    expect(update(change(index, { name: 'Another name' }))).toBe(1)
    expect(setEquipment).not.toHaveBeenCalled()
    const position = { ...chiller.position, y_m: chiller.position.y_m - 1 }
    expect(update(change(index, { position }))).toBe(1)
    expect(setEquipment).toHaveBeenCalled()
    setEquipment.mockRestore()
  })

  it('has no ceiling left on a floor whose rooms differ a little in height', () => {
    const [high, low] = rowOf(2).rooms
    if (!high || !low) throw new Error('There are not two rooms')
    const { x_m, y_m } = low.position
    const split: Model = {
      ...model,
      equipment: [],
      rooms: [
        { ...high, size: { ...high.size, height_m: 3.3 } },
        { ...low, position: { x_m, y_m, z_m: 0.4 }, size: { ...low.size, height_m: 2.6 } },
      ],
    }
    const { view, seenIn } = show(split)
    expect(view.floors).toEqual(['Floor 1'])
    const { from, to } = roomIn(planOf(split), low.id).inside
    // Right above the walls, where their dark tops end.
    const lid: Block = { from: [from[0], to[1] + 0.015, from[2]], to: [to[0], to[1] + 0.3, to[2]] }
    expect(seenIn(lid)).not.toEqual(new Set())
    view.setTopFloor(0)
    expect(seenIn(lid)).toEqual(new Set())
  })
})

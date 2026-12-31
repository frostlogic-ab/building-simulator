import {
  Box3,
  InstancedMesh,
  Matrix4,
  Mesh,
  MeshStandardNodeMaterial,
  type Object3D,
  Vector3,
} from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import connectionsFile from '../../../templates/office/connections.json'
import constructionsFile from '../../../templates/office/constructions.json'
import equipmentFile from '../../../templates/office/equipment.json'
import roomsFile from '../../../templates/office/rooms.json'
import { createBuildingModel } from '../../src/renderer/building/building-view'
import { peopleIn } from '../../src/renderer/building/conditions'
import { inTheWay } from '../../src/renderer/building/furnish'
import { type Block, footprintsOf, planOf } from '../../src/renderer/building/plan'
import type { Crowd } from '../../src/renderer/people/crowd'
import { isSeated } from '../../src/renderer/people/figure'
import { Floor, type Footprint, type Spot2 } from '../../src/renderer/people/floor'
import { PeopleInRoom } from '../../src/renderer/people/room'
import { RISE, Round, type Stop } from '../../src/renderer/people/round'
import type { Materials } from '../../src/renderer/scene/materials'
import { firstMoment, type StateMessage } from '../../src/renderer/state/building'
import type { Model } from '../../src/shared/api'
import workday from '../fixtures/office-workday.json'

/** Stands in for the library, which needs a browser to load its images. */
const shared = new MeshStandardNodeMaterial()
const materials = new Proxy({} as Materials, { get: () => shared })

const model = {
  ...constructionsFile,
  rooms: roomsFile.rooms,
  stairs: roomsFile.stairs,
  equipment: equipmentFile.equipment,
  connections: connectionsFile.connections,
  points: [],
} as unknown as Model
const plan = planOf(model)
const footprints = footprintsOf(model, plan.turns)
const { storeys } = createBuildingModel(plan, materials, footprints)
const furnished = storeys.flatMap((it) => it.furnished ?? [])
const crowds = furnished.map(({ crowd }) => crowd)

/** Shows so many people in the rooms on all floors. */
const show = (people: Readonly<Record<string, number>>, to: readonly Crowd[] = crowds) => {
  for (const crowd of to) crowd.show((room) => people[room] ?? 0)
}

/** Where each person stands who is drawn, taken only from the meshes. */
function drawn(object: Object3D, onlyWithShadow = false): Vector3[] {
  const places: Vector3[] = []
  const place = new Matrix4()
  for (const mesh of object.children) {
    if (!(mesh instanceof InstancedMesh) || !mesh.visible || mesh.name !== 'person') continue
    if (onlyWithShadow && !mesh.castShadow) continue
    for (let i = 0; i < mesh.count; i++) {
      mesh.getMatrixAt(i, place)
      // Whoever is not there has no size.
      if (Math.abs(place.determinant()) > 0.5) {
        places.push(new Vector3().setFromMatrixPosition(place))
      }
    }
  }
  return places
}

/** Where everyone is who throws a shadow, as text. */
const drawnStill = (object: Object3D): string =>
  JSON.stringify(drawn(object, true).map((it) => it.toArray()))

function countIn({ from, to }: Block): number {
  const box = new Box3(new Vector3(...from), new Vector3(...to)).expandByScalar(0.001)
  return crowds.flatMap(({ object }) => drawn(object)).filter((it) => box.containsPoint(it)).length
}

const countAll = () => Object.fromEntries(plan.rooms.map(({ id, inside }) => [id, countIn(inside)]))

const NOBODY = Object.fromEntries(plan.rooms.map(({ id }) => [id, 0]))
/** What the rooms of the template are planned for, by the hours in which they are in use. */
const planned = (hour: number): Record<string, number> => {
  const isIn = (from: number, to: number) => hour >= from && hour < to
  return {
    ...NOBODY,
    ...(isIn(7, 19) && {
      reception: 4,
      'open-office-2': 8,
      'meeting-room': 7,
      'quiet-room': 3,
      'open-office-3': 15,
      boardroom: 6,
      'project-studio': 5,
    }),
    ...(isIn(11, 14) && { restaurant: 12 }),
    ...(isIn(7, 15) && { kitchen: 2 }),
  }
}

describe('the people in the office', () => {
  it.each(workday.map((it) => [it.time.slice(11, 16), it] as const))(
    'are as many in each room as the core has calculated at %s',
    (_, { time, people }) => {
      const message = {
        type: 'state',
        time,
        points: {},
        programs: [],
        activity: [],
        people_in_rooms: people,
      } as unknown as StateMessage
      const building = firstMoment(model, message)
      for (const crowd of crowds) {
        crowd.show((id) => {
          const room = model.rooms.find((it) => it.id === id)
          return room ? peopleIn(building, room) : 0
        })
      }
      expect(countAll()).toEqual(people)
      // And the core has calculated what the building file says.
      expect(people).toEqual(planned(Number(time.slice(11, 13))))
      const shown = crowds.flatMap((it) => it.shown)
      expect(Object.fromEntries(shown.map((it) => [it.id, it.people]))).toEqual(people)
    },
  )

  it('are recorded for each hour of a workday', () => {
    expect(workday.map(({ time }) => Number(time.slice(11, 13)))).toEqual([...Array(24).keys()])
    expect(new Date(`${workday[0]?.time ?? ''}Z`).getUTCDay()).toBe(1)
  })

  it('are just as many while some of them walk around, and again from far away', () => {
    const people = planned(12)
    show(people)
    let [walked, told] = [0, 0]
    for (let second = 0; second < 90; second++) {
      // It says so whenever a seated figure comes or goes, for the sake of its shadow.
      const seated = crowds.map(({ object }) => drawnStill(object))
      const moved = crowds.map((crowd) => crowd.tick(1))
      crowds.forEach(({ object }, i) => {
        if (drawnStill(object) !== seated[i]) expect(moved[i]).toBe(true)
      })
      if (moved.includes(true)) told += 1
      const isMoving = crowds.some(({ object }) =>
        object.children.some((it) => {
          const place = new Matrix4()
          if (it.name !== 'limb' || !(it instanceof InstancedMesh)) return false
          return Array.from({ length: it.count }).some((_, i) => {
            it.getMatrixAt(i, place)
            return place.determinant() > 0.5
          })
        }),
      )
      if (isMoving) walked += 1
      if (second % 9 === 0) expect(countAll()).toEqual(people)
    }
    expect(walked).toBeGreaterThan(30)
    expect(told).toBeGreaterThan(5)
    expect(told).toBeLessThan(60)
    for (const crowd of crowds) crowd.setDetail('far')
    expect(countAll()).toEqual(people)
    for (const crowd of crowds) crowd.setDetail('near')
    // Whoever is back at once says so, for the sake of their shadow.
    const back = () => {
      const before = crowds.map(({ object }) => drawnStill(object))
      const told = crowds.map((crowd) => crowd.restart())
      expect(told).toEqual(crowds.map(({ object }, i) => drawnStill(object) !== before[i]))
      return told
    }
    expect(back()).toContain(true)
    expect(countAll()).toEqual(people)
    expect(back()).not.toContain(true)
  })

  it('are as many as someone asks for, also when there are too few chairs', () => {
    for (const share of [0.5, 1]) {
      const people = Object.fromEntries(
        model.rooms.map(({ id, size }) => [
          id,
          Math.floor(Math.ceil(size.width_m * size.depth_m) * share),
        ]),
      )
      show(people)
      expect(countAll()).toEqual(people)
    }
    show({})
    expect(countAll()).toEqual(NOBODY)
  })

  it('come from the hours of the room in a recording from before the core told them', () => {
    const room = model.rooms.find(({ id }) => id === 'restaurant')
    if (!room) throw new Error('The office has no restaurant')
    const at = (time: string, it = room) => {
      const points = { [`${room.id}/people`]: { true_value: 9 } }
      const message = { type: 'state', time, points, programs: [], activity: [] }
      return peopleIn(firstMoment(model, message as unknown as StateMessage), it)
    }
    expect(at('2026-01-12T10:59:59')).toBe(0)
    expect(at('2026-01-12T11:00:00')).toBe(9)
    expect(at('2026-01-12T13:59:59.500')).toBe(9)
    expect(at('2026-01-12T14:00:00')).toBe(0)
    // On a Saturday
    expect(at('2026-01-17T12:00:00')).toBe(0)
    const { in_use: _, ...always } = room
    expect(at('2026-01-17T03:00:00', always)).toBe(9)
  })
})

/** What someone would touch at this distance from the middle of their body, in metres. */
const TOUCHES = 0.18

/**
 * The triangles of the furniture that a person can walk against, seen from above, in cells of a
 * metre. They come from what is drawn, and not from what the paths are made with.
 */
function trianglesIn(group: Object3D, floor: number): Map<string, Footprint[]> {
  const cells = new Map<string, Footprint[]>()
  group.traverse((object) => {
    if (!(object instanceof Mesh) || object.userData['twin']) return
    const mesh = object as Mesh
    const position = mesh.geometry.getAttribute('position')
    const index = mesh.geometry.getIndex()
    const count = index?.count ?? position.count
    const place = new Matrix4()
    for (let k = 0; k < (mesh instanceof InstancedMesh ? mesh.count : 1); k++) {
      if (mesh instanceof InstancedMesh) mesh.getMatrixAt(k, place)
      const corners = Array.from({ length: position.count }, (_, i) =>
        new Vector3().fromBufferAttribute(position, i).applyMatrix4(place),
      )
      for (let i = 0; i < count; i += 3) {
        const three = [0, 1, 2].flatMap((it) => corners[index?.getX(i + it) ?? i + it] ?? [])
        const box = new Box3().setFromPoints(three)
        if (box.max.y < floor + 0.1 || box.min.y > floor + 1.8) continue
        const it: Footprint = { from: [box.min.x, box.min.z], to: [box.max.x, box.max.z] }
        for (let x = Math.floor(box.min.x) - 1; x <= box.max.x + 1; x++) {
          for (let z = Math.floor(box.min.z) - 1; z <= box.max.z + 1; z++) {
            const key = `${String(x)} ${String(z)}`
            cells.set(key, [...(cells.get(key) ?? []), it])
          }
        }
      }
    }
  })
  return cells
}

const away = ([x, z]: Spot2, { from, to }: Footprint) =>
  Math.hypot(Math.max(from[0] - x, 0, x - to[0]), Math.max(from[1] - z, 0, z - to[1]))

describe('the paths in the office', () => {
  const rooms = storeys.flatMap(({ base, furnished: it }) => {
    if (!it) return []
    const onFloor = plan.rooms.filter(({ inside }) => inside.from[1] === base)
    const equipment = inTheWay(onFloor, footprints)
    const cells = trianglesIn(it.furniture, base)
    return it.crowd.described.map((room) => ({ room, equipment, cells, plan: onFloor }))
  })

  it.each(
    rooms.filter(({ room }) => room.visits.length > 0).map((it) => [it.room.name, it] as const),
  )(
    'go around the walls, the furniture and the equipment in: %s',
    (_, { room, equipment, cells, plan: onFloor }) => {
      const people = new PeopleInRoom(room, equipment)
      const inside = onFloor.find(({ id }) => id === room.id)?.inside
      if (!inside) throw new Error(`The plan has no ${room.id}`)
      let found = 0
      for (let person = 0; person < room.places.length; person++) {
        for (let visit = 0; visit < room.visits.length; visit++) {
          const round = people.roundOf(person, visit)
          if (!round) continue
          found += 1
          const home = people.placesFor(person + 1)[person]
          // Whoever gets up is still in touch with their own chair, and is close to it.
          const rising = home && isSeated(home.pose) ? RISE : 0
          for (let second = 0; second <= round.seconds; second += 0.08) {
            const { at } = round.at(second)
            if (second < rising || second > round.seconds - rising) {
              const [x, z] = home?.at ?? [0, 0]
              expect(Math.hypot(at[0] - x, at[1] - z)).toBeLessThan(1)
              continue
            }
            const walls = Math.min(
              at[0] - inside.from[0],
              inside.to[0] - at[0],
              at[1] - inside.from[2],
              inside.to[2] - at[1],
            )
            expect(walls).toBeGreaterThan(TOUCHES)
            for (const { from, to } of plan.stairs) {
              if (from[1] > inside.from[1] + 1 || to[1] < inside.from[1] + 1) continue
              expect(away(at, { from: [from[0], from[2]], to: [to[0], to[2]] })).toBeGreaterThan(
                TOUCHES,
              )
            }
            const near =
              cells.get(`${String(Math.floor(at[0]))} ${String(Math.floor(at[1]))}`) ?? []
            const closest = [...near, ...equipment].reduce((least, it) => {
              return Math.min(least, away(at, it))
            }, Infinity)
            expect(closest, `${room.name} at ${at.join(', ')}`).toBeGreaterThan(TOUCHES)
          }
        }
      }
      expect(found).toBeGreaterThan(0)
    },
  )

  it('are there in every room where people work', () => {
    const inUse = Object.entries(planned(12)).flatMap(([id, count]) => (count > 0 ? [id] : []))
    const withWalks = rooms.flatMap(({ room, equipment }) => {
      const count = planned(12)[room.id] ?? 0
      return new PeopleInRoom(room, equipment).nextRound(count, 0) ? [room.id] : []
    })
    // Both cooks stay at the stove, and there is nobody else in the kitchen.
    expect(withWalks.sort()).toEqual(inUse.filter((id) => id !== 'kitchen').sort())
  })
})

describe('a floor', () => {
  const area: Footprint = { from: [0, 0], to: [10, 6] }
  /** Two rows of shelves, as in a store, with aisles of 1.5 m. */
  const shelves: Footprint[] = [
    { from: [1.5, 1.5], to: [8.5, 2] },
    { from: [1.5, 3.5], to: [8.5, 4] },
  ]
  const floor = new Floor(area, shelves)
  const stop = (x: number, z: number, seconds = 2): Stop => ({
    at: [x, z],
    turn: 0,
    pose: 'standing',
    seconds,
  })

  it('has a way around what stands on it, for a customer with a trolley', () => {
    const stops = [stop(0.5, 5.5, 0), stop(5, 2.75), stop(5, 0.75), stop(9.5, 5.5)]
    const round = Round.through(floor, stops, 'pushing')
    if (!round) throw new Error('There is no way through the store')
    expect(round.paths).toHaveLength(3)
    let last = round.at(0)
    for (let second = 0; second < round.seconds; second += 0.05) {
      const now = round.at(second)
      expect(now.manner).toBe('pushing')
      for (const it of shelves) expect(away(now.at, it)).toBeGreaterThan(TOUCHES)
      // Nobody jumps.
      expect(Math.hypot(now.at[0] - last.at[0], now.at[1] - last.at[1])).toBeLessThan(0.1)
      last = now
    }
    expect(round.at(0).at).toEqual([0.5, 5.5])
    expect(round.at(1e6)).toMatchObject({ at: [9.5, 5.5], stride: 0 })
  })

  it('has no way through a wall, or into something', () => {
    const wall: Footprint = { from: [4, 0], to: [4.1, 6] }
    expect(new Floor(area, [wall]).route([1, 1], [9, 1])).toBeNull()
    expect(floor.route([1, 1], [5, 1.8])).toBeNull()
  })

  it('has no way through someone who stands there', () => {
    const narrow: Footprint = { from: [0, 0], to: [6, 0.9] }
    expect(new Floor(narrow, []).route([0.5, 0.45], [5.5, 0.45])).not.toBeNull()
    expect(new Floor(narrow, [], [[3, 0.45]]).route([0.5, 0.45], [5.5, 0.45])).toBeNull()
  })
})

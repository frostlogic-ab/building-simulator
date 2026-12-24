import type { Group } from 'three/webgpu'
import { Parts, type Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import {
  addBench,
  addChair,
  addLamp,
  addPendant,
  addPlant,
  addRoundTable,
  addRug,
  addShelf,
  addSofa,
  BENCH,
  numbers,
} from './furniture'
import { addPerson, type Seat } from './people'
import type { RoomPlan } from './plan'

export interface Office {
  furniture: Group
  /** The lamps and the screens: everything that gives light while the room is in use. */
  lights: Group
  people: Group
}

/** The width of the corner to meet in, and the narrowest room that has one. */
const CORNER = 3.6
const NARROWEST_WITH_CORNER = 8

/** Desks with an aisle around them, as many as fit in this width or depth. */
const benchesIn = (length: number, size: number, aisle: number) =>
  Math.floor((length + 0.1) / (size + aisle))

/** Furnishes a room as an open office, as in the 3D design. A larger room has more desks. */
export function createOffice(room: RoomPlan, materials: Materials): Office {
  const furniture = new Parts()
  const lights = new Parts()
  const people = new Parts()
  const random = numbers(7)
  const { from, to } = room.inside
  const [width, depth] = [to[0] - from[0], to[2] - from[2]]
  const floor = from[1]
  const at = (x: number, z: number): Point => [x, floor, z]

  const hasCorner = width >= NARROWEST_WITH_CORNER && depth >= 5
  const forDesks = hasCorner ? width - CORNER : width
  const columns = benchesIn(forDesks, BENCH.width, 0.7)
  const rows = benchesIn(depth, BENCH.depth, 0.7)
  const seats: Seat[] = []
  for (let column = 0; column < columns; column++) {
    for (let row = 0; row < rows; row++) {
      const x = from[0] + ((column + 0.5) * forDesks) / columns
      const z = from[2] + ((row + 0.5) * depth) / rows
      const chairs = addBench(furniture, lights, { at: at(x, z) }, random)
      seats.push(...chairs.map((chair): Seat => ({ ...chair, pose: 'desk' })))
    }
  }

  const corners: [number, number, number][] = [[from[0] + 0.4, to[2] - 0.5, 1.05]]
  if (hasCorner) {
    seats.unshift(...addCorner(furniture, lights, room, random))
    corners.push([to[0] - 0.45, to[2] - 0.45, 1.1], [to[0] - CORNER + 0.35, from[2] + 0.45, 1])
  } else if (width > 2 && depth > 2) {
    corners.push([to[0] - 0.4, from[2] + 0.45, 1])
  }
  corners.push([from[0] + 0.4, from[2] + 0.45, 0.95])
  for (const [x, z, size] of corners) addPlant(furniture, { at: at(x, z) }, size, random)

  addLamps(furniture, lights, room)

  // A few people in different places, always the same ones.
  const mixed = seats
    .map((seat, i) => ({ seat, order: Math.sin((i + 1) * 99.1) }))
    .sort((a, b) => a.order - b.order)
  mixed.slice(0, room.people).forEach(({ seat }, i) => {
    addPerson(people, seat, i)
  })

  return {
    furniture: furniture.build(materials),
    lights: lights.build(materials),
    people: people.build(materials),
  }
}

/** A round table to talk at in front, and a sofa and books in the back. Gives its seats. */
function addCorner(
  furniture: Parts,
  lights: Parts,
  { inside: { from, to } }: RoomPlan,
  random: () => number,
): Seat[] {
  const [floor, ceiling] = [from[1], to[1]]
  const x = to[0] - CORNER / 2 + 0.05
  const front = to[2] - 2.1
  const spot = (dx: number, z: number, turn = 0) => ({
    at: [x + dx, floor, z] as const,
    turn,
  })

  addRug(furniture, spot(0, front), 'cream', 2.9, 2.7)
  addRoundTable(furniture, spot(0, front), 0.55)
  addChair(furniture, spot(0, front - 0.85), 'ochre')
  addChair(furniture, spot(-0.85, front, Math.PI / 2), 'ochre')
  addChair(furniture, spot(0.85, front, -Math.PI / 2), 'ochre')
  addPendant(furniture, lights, { at: [x, ceiling, front] }, 0.7)

  const back = from[2] + 1.75
  addRug(furniture, spot(0.15, back + 0.35), 'felt', 2.6, 2.1)
  addSofa(furniture, spot(0.1, back - 0.4), 'rust', 2.1)
  addRoundTable(furniture, spot(0.1, back + 0.65), 0.36)
  addShelf(
    furniture,
    { at: [to[0] - 0.2, floor, back + 0.1], turn: -Math.PI / 2 },
    1.8,
    1.9,
    random,
  )
  return [
    { ...spot(-0.35, back - 0.35), pose: 'sofa' },
    { ...spot(-0.83, front, Math.PI / 2), pose: 'desk' },
  ]
}

/** Rows of long lamps from left to right, about three metres apart. */
function addLamps(furniture: Parts, lights: Parts, { inside: { from, to } }: RoomPlan): void {
  const [width, depth] = [to[0] - from[0], to[2] - from[2]]
  const inRow = Math.max(1, Math.round(width / 4))
  const rows = Math.max(1, Math.round(depth / 3))
  for (let row = 0; row < rows; row++) {
    const z = from[2] + ((row + 0.5) * depth) / rows
    for (let i = 0; i < inRow; i++) {
      const x = from[0] + ((i + 0.5) * width) / inRow
      addLamp(furniture, lights, { at: [x, to[1], z] }, (width / inRow) * 0.72)
    }
  }
}

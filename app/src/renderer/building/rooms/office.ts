import type { RoomPlace } from '../../people/room'
import {
  BENCH,
  bookshelf,
  chair,
  pendant,
  plant,
  putBench,
  roundTable,
  rug,
  sofa,
} from '../furniture'
import type { FurnitureSet, Space } from './set'

/** The width of the corner to meet in, and the narrowest room that has one. */
const CORNER = 3.6
const NARROWEST_WITH_CORNER = 8
/** A room as deep as this has books at the back instead, as the large office of the 3D design. */
const DEEP = 10
const BOOKS_DEPTH = 2.6

/** Desks with an aisle around them, as many as fit in this width or depth. */
const benchesIn = (length: number, size: number, aisle: number) =>
  Math.floor((length + 0.1) / (size + aisle))

/** The part of a room that has desks: so wide from the left, and all but `behind` at the back. */
interface ForDesks {
  width: number
  behind: number
  /** Between two rows. */
  aisle: number
}

/** Fills this part of the room with groups of four desks. Gives their chairs. */
export function putBenches(space: Space, { width, behind, aisle }: ForDesks): RoomPlace[] {
  const depth = space.depth - behind
  const columns = benchesIn(width, BENCH.width, 0.7)
  const rows = benchesIn(depth, BENCH.depth, aisle)
  const seats: RoomPlace[] = []
  for (let column = 0; column < columns; column++) {
    for (let row = 0; row < rows; row++) {
      const x = ((column + 0.5) * width) / columns
      const z = behind + ((row + 0.5) * depth) / rows
      const at = [space.from[0] + x, space.floor, space.from[2] + z] as const
      const chairs = putBench(space.furnishing, at, space.random)
      for (const { at: spot, turn } of chairs) {
        seats.push({ at: [spot[0], spot[2]], turn, pose: 'desk' })
      }
    }
  }
  return seats
}

/** An open office, as in the 3D design. A larger room has more desks. */
export const office: FurnitureSet = {
  furnish: (space) => {
    const { width, depth } = space
    const isDeep = depth >= DEEP
    const hasCorner = !isDeep && width >= NARROWEST_WITH_CORNER && depth >= 5
    const seats = putBenches(space, {
      width: hasCorner ? width - CORNER : width,
      behind: isDeep ? BOOKS_DEPTH : 0,
      aisle: isDeep ? 1.4 : 0.7,
    })

    const corners: [number, number, number][] = [[0.4, depth - 0.5, 1.05]]
    if (hasCorner) {
      seats.unshift(...putCorner(space))
      corners.push([width - 0.45, depth - 0.45, 1.1], [width - CORNER + 0.35, 0.45, 1])
    } else if (width > 2 && depth > 2) {
      corners.push([width - 0.4, isDeep ? depth - 0.5 : 0.45, 1])
    }
    corners.push([0.4, 0.45, 0.95])
    corners.forEach(([x, z, size], i) => {
      space.put(plant(i), x, z, i * 1.3, size)
    })
    if (isDeep) putBooks(space)
    return seats
  },
}

/** Low shelves in the middle of the room, with a plant between them. */
function putBooks({ width, put, visit }: Space): void {
  const shelves = Math.floor((width - 1) / 4.5)
  for (let i = 0; i < shelves; i++) {
    const x = ((i + 0.5) * width) / shelves
    put(bookshelf(2.4, 1.3, (i % 2) + 1), x, 1.6)
    visit(x + 0.4, 2.2, Math.PI)
    if (i > 0) put(plant(i), (i * width) / shelves, 1.5, i, 0.8)
  }
}

/** A round table to talk at in front, and a sofa and books in the back. Gives its seats. */
function putCorner({ width, depth, put, hang, seat, visit }: Space): RoomPlace[] {
  const x = width - CORNER / 2 + 0.05
  const front = depth - 2.1
  put(rug('cream', 2.9, 2.7), x, front)
  put(roundTable(0.55), x, front)
  put(chair('ochre'), x, front - 0.85)
  put(chair('ochre'), x - 0.85, front, Math.PI / 2)
  put(chair('ochre'), x + 0.85, front, -Math.PI / 2)
  hang(pendant(0.7), x, front)

  const back = 1.75
  put(rug('felt', 2.6, 2.1), x + 0.15, back + 0.35)
  put(sofa('rust', 2.1), x + 0.1, back - 0.4)
  put(roundTable(0.36), x + 0.1, back + 0.65)
  put(bookshelf(1.8, 1.9), width - 0.2, back + 0.1, -Math.PI / 2)
  visit(width - 0.75, back + 1.1, 2.4)
  return [seat(x - 0.35, back - 0.35, 0, 'sofa'), seat(x - 0.83, front, Math.PI / 2, 'desk')]
}

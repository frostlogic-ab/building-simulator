import type { RoomPlace } from '../../people/room'
import { BENCH, putBench } from '../furniture'
import type { Space } from './set'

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

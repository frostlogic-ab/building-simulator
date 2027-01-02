import type { Point } from '../../scene/geometry'
import type { RoomPlace } from '../../people/room'
import type { Place } from '../../people/round'
import type { Furnishing, Furniture } from '../furniture'
import type { Block } from '../plan'

/** The part of a room that furniture can stand in: a box from its floor to its ceiling. */
export interface Space {
  readonly from: Point
  readonly to: Point
  readonly width: number
  readonly depth: number
  readonly floor: number
  readonly ceiling: number
  /** The same "random" numbers from 0 to 1 every time. */
  readonly random: () => number
  /** Puts a piece on the floor, `x` metres from the left and `z` metres from the back. */
  readonly put: (piece: Furniture, x: number, z: number, turn?: number, size?: number) => void
  /** Hangs a piece from the ceiling. */
  readonly hang: (piece: Furniture, x: number, z: number) => void
  /**
   * Puts a piece against the left or the right wall, where neither a door nor equipment is. `width`
   * and `depth` are its size. Gives its middle, or nothing when there is no such place.
   */
  readonly putAtWall: (
    piece: Furniture,
    wall: 'left' | 'right',
    width: number,
    depth: number,
  ) => { readonly x: number; readonly z: number } | undefined
  /** Whether no equipment stands in this part of the floor. `x` and `z` are its middle, as in `put`. */
  readonly isFree: (x: number, z: number, width: number, depth: number) => boolean
  /** The same, and whether it is in the room, and whoever comes through a door can also pass it. */
  readonly isClear: (x: number, z: number, width: number, depth: number) => boolean
  /** The middle of the doors into the building, if they are in one of the walls of this room. */
  readonly entrance: { readonly x: number; readonly z: number; readonly width: number } | null
  /** How far from the back the door for the goods is, if it is in the right wall. */
  readonly goodsDoor: number | null
  /** A place to sit or stand, in the coordinates of the plan. */
  readonly seat: (x: number, z: number, turn: number, pose: RoomPlace['pose']) => RoomPlace
  /**
   * Somewhere that people walk to from time to time, for example in front of a shelf. They look the
   * way `turn` says. When something stands there, nobody goes.
   */
  readonly visit: (x: number, z: number, turn: number, pose?: Place['pose']) => void
  readonly furnishing: Furnishing
}

/** The furniture for one use of a room. */
export interface FurnitureSet {
  /** Whether the lamps are on day and night. */
  readonly isAlwaysLit?: boolean
  /** Fills the room, whatever its size, and gives the places for people. When it has too few, they stand. */
  furnish(space: Space): RoomPlace[]
}

/** The largest part of a room that is left beside something that stands in it. */
export function besideOf(room: Block, obstacles: readonly Block[]): Block {
  return obstacles.reduce((free, it) => {
    const overlaps = [0, 1, 2].every(
      (axis) =>
        it.from[axis as 0] < free.to[axis as 0] - 0.01 &&
        it.to[axis as 0] > free.from[axis as 0] + 0.01,
    )
    if (!overlaps) return free
    const [x0, y0, z0] = free.from
    const [x1, y1, z1] = free.to
    const parts: Block[] = [
      { from: [x0, y0, it.to[2]], to: [x1, y1, z1] },
      { from: [x0, y0, z0], to: [x1, y1, it.from[2]] },
      { from: [x0, y0, z0], to: [it.from[0], y1, z1] },
      { from: [it.to[0], y0, z0], to: [x1, y1, z1] },
    ]
    const area = ({ from, to }: Block) =>
      Math.max(0, to[0] - from[0]) * Math.max(0, to[2] - from[2])
    return parts.reduce((best, part) => (area(part) > area(best) ? part : best))
  }, room)
}

import type { RoomPlace } from '../../people/room'
import { buffet, chair, cup, lifted, pendant, plant, plate, table } from '../furniture'
import type { FurnitureSet } from './set'

/** A table for four, and what it takes with its chairs and an aisle. From the 3D design. */
const TABLE = { width: 1.7, depth: 0.85 }
/** The height of its top. */
const TOP = 0.763
const [WIDE, DEEP] = [2.9, 2.7]
/** The counter with the food takes this much at the back of a large restaurant. */
const FOOD = 2

/** Tables for four with a lamp over each, and a counter with the food. */
export const restaurant: FurnitureSet = {
  furnish: ({ width, depth, random, put, hang, seat, visit }) => {
    const hasFood = depth >= FOOD + DEEP + 0.4 && width >= 4
    const behind = hasFood ? FOOD : 0
    const columns = Math.floor((width - 0.2) / WIDE)
    const rows = Math.floor((depth - behind) / DEEP)
    const seats: RoomPlace[] = []
    for (let i = 0; i < columns * rows; i++) {
      const row = Math.floor(i / columns)
      const x = (((i % columns) + 0.5) * width) / columns
      const z = behind + ((row + 0.5) * (depth - behind)) / rows
      put(table(TABLE.width, TABLE.depth), x, z)
      hang(pendant(0.96), x, z)
      const colour = row % 2 === 0 ? 'rust' : 'cream'
      for (const side of [1, -1]) {
        for (const dx of [-0.425, 0.425]) {
          const turn = side > 0 ? Math.PI : 0
          put(chair(colour), x + dx, z + side * (TABLE.depth / 2 + 0.3), turn)
          seats.push(seat(x + dx, z + side * (TABLE.depth / 2 + 0.28), turn, 'eating'))
        }
      }

      if (random() > 0.5) put(lifted(cup('white'), TOP), x + 0.1, z)
      for (const [dx, dz] of [
        [-0.42, 0.24],
        [0.42, -0.24],
      ] as const) {
        if (random() > 0.3) put(lifted(plate, TOP), x + dx, z + dz)
      }
    }
    if (hasFood) {
      const long = Math.min(4.6, width - 2.4)
      put(buffet(long), width / 2, 0.6)
      for (const share of [-0.35, 0, 0.35]) visit(width / 2 + share * long, 1.45, Math.PI)
      put(plant(0), 0.55, 0.6, 0, 1.2)
      put(plant(1), width - 0.55, 0.6, 1, 1.1)
    }
    return seats
  },
}

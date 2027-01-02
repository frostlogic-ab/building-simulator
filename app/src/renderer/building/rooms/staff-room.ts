import type { RoomPlace } from '../../people/room'
import { chair, fridge, plant, rug, sofa, table } from '../furniture'
import { lockers, pantry } from '../store-furniture'
import type { FurnitureSet } from './set'

const TABLE = { width: 3.4, depth: 1.1, apart: 4.6 }

/** A table to eat at, a small kitchen and lockers at the back, and sofas in front. */
export const staffRoom: FurnitureSet = {
  furnish: ({ width, depth, put, isClear, seat }) => {
    if (width < 3 || depth < 3) return []
    const seats: RoomPlace[] = []
    if (isClear(1.7, 0.4, 2.4, 0.7)) put(pantry(2.4), 1.7, 0.36)
    if (isClear(3.4, 0.45, 0.8, 0.8)) put(fridge, 3.4, 0.45)
    const count = Math.min(8, Math.floor((width - 5) / 0.38))
    const long = count * 0.38
    if (count > 1 && isClear(width - long / 2 - 0.3, 0.3, long, 0.5)) {
      put(lockers(count), width - long / 2 - 0.3, 0.28)
    }
    const hasSofa = width > 9
    const end = hasSofa ? width - 4.4 : width
    const z = depth > 5 ? depth * 0.55 : depth / 2
    const tables = Math.max(1, Math.floor((end - 0.6) / TABLE.apart))
    for (let i = 0; i < tables; i++) {
      const x = ((i + 0.5) * end) / tables
      if (!isClear(x, z, TABLE.width, TABLE.depth + 1.6)) continue
      put(table(TABLE.width, TABLE.depth), x, z)
      for (let k = 0; k < 3; k++) {
        for (const side of [1, -1]) {
          const [at, turn] = [x - 1.1 + k * 1.1, side > 0 ? Math.PI : 0]
          put(chair(k % 2 === 0 ? 'sage' : 'ochre'), at, z + side * 0.88, turn)
          seats.push(seat(at, z + side * 0.86, turn, 'eating'))
        }
      }
    }
    if (hasSofa) {
      const x = width - 2.1
      put(rug('cream', 3, 2.6), x, z + 0.3)
      put(sofa('rust', 2.2), x, z - 0.6)
      for (const aside of [-0.5, 0.5]) seats.push(seat(x + aside, z - 0.55, 0, 'sofa'))
    }
    put(plant(1), width - 0.6, depth - 0.7, 1)
    return seats
  },
}

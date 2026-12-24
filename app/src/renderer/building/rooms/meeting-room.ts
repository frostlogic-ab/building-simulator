import { bigScreen, chair, laptop, pendant, plant, rug, table } from '../furniture'
import type { Seat } from '../people'
import type { FurnitureSet } from './set'

/** One long table with chairs on both sides, and a screen that all can see. */
export const meetingRoom: FurnitureSet = {
  hasPeople: true,
  furnish: ({ width, depth, random, put, hang, seat }) => {
    if (width < 2.4 || depth < 2.6) return []
    put(rug('navy', width - 0.06, depth - 0.06), width / 2, depth / 2)
    const long = Math.min(4.6, Math.max(1.2, width - 2.8))
    const across = Math.min(1.3, Math.max(0.8, depth - 2.6))
    const [x, z] = [width / 2, depth > 6 ? depth * 0.6 : depth / 2]
    put(rug('felt', Math.min(width - 0.5, long + 0.7), across + 1.9), x, z, 0)
    put(table(long, across), x, z)
    const seats: Seat[] = []
    const chairs = Math.max(1, Math.floor(long / 0.75))
    for (let i = 0; i < chairs; i++) {
      for (const side of [1, -1]) {
        const at = x - long / 2 + ((i + 0.5) * long) / chairs
        const turn = side > 0 ? Math.PI : 0
        put(chair('ochre'), at, z + side * (across / 2 + 0.3), turn)
        seats.push(seat(at, z + side * (across / 2 + 0.28), turn, 'desk'))
        if (random() > 0.35) put(laptop, at, z + side * (across / 2 - 0.22))
      }
    }
    put(bigScreen(Math.min(2.4, width - 1), 1.3), width * 0.42, 0.4)
    const lamps = Math.max(1, Math.round(long / 1.7))
    for (let i = 0; i < lamps; i++)
      hang(pendant(0.96), x - long / 2 + ((i + 0.5) * long) / lamps, z)
    put(plant(0), width - 0.6, depth - 0.9, 0, 0.9)
    return seats
  },
}

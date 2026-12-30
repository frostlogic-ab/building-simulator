import type { RoomPlace } from '../../people/room'
import { plant, receptionDesk, roundTable, rug, sofa, wallScreen } from '../furniture'
import type { FurnitureSet, Space } from './set'

/** A counter where guests are received, and sofas to wait in at the front. */
export const reception: FurnitureSet = {
  furnish: (space) => {
    const { width, depth, put, seat, visit } = space
    if (width < 2.8 || depth < 2.8) return []
    const seats: RoomPlace[] = []
    const isDeep = depth >= 7
    if (width >= 4 && depth >= 4) {
      const desk = Math.min(3.4, width - 2.4)
      const [x, z] = [Math.max(desk / 2 + 1.2, width * 0.62), depth * (isDeep ? 0.36 : 0.5)]
      put(receptionDesk(desk), x, z)
      seats.push(
        { ...seat(x - 0.6, z - 0.75, 0, 'working'), isFirst: true },
        seat(x + 0.5, z + 0.95, Math.PI, 'standing'),
      )
      if (depth >= 6) put(wallScreen(Math.min(3, desk), 1.4), x - 0.6, 0.02)
      visit(x - desk / 2 - 0.3, z + 1, 2.6)
    }
    if (isDeep || seats.length === 0) seats.push(...putLounge(space))
    put(plant(0), 0.6, depth - 0.7, 0, 1.3)
    if (isDeep) {
      put(plant(2), width - 0.8, depth - 0.9, 1, 1.2)
      put(plant(1), 0.7, 0.8, 2, 1.2)
    }
    return seats
  },
}

/** Sofas that look into the room, with a table before them. */
function putLounge({ width, depth, put, seat, visit }: Space): RoomPlace[] {
  const back = depth - 0.95
  const hasTwo = width >= 6
  const [long, x] = hasTwo ? [2.2, width * 0.28] : [Math.min(1.9, width - 1.4), width / 2 + 0.2]
  const middle = hasTwo ? width * 0.45 : x
  const wide = hasTwo ? 5 : width - 0.6
  put(rug('cream', wide, 2.4), middle, depth - 1.5)
  put(sofa('rust', long), x, back, Math.PI)
  const seats = [
    seat(x - 0.4, back - 0.05, Math.PI, 'sofa'),
    seat(x + 0.4, back - 0.05, Math.PI, 'sofa'),
  ]
  if (hasTwo) {
    const next = x + 3
    put(sofa('sage', 1.4), next, back, Math.PI)
    seats.push(seat(next, back - 0.05, Math.PI, 'sofa'))
    // Between the two, so that everyone can still get up.
    put(roundTable(0.42), x + 1.65, back - 0.75)
    visit(width - 1, depth * 0.62, -2.2)
  }
  return seats
}

import type { RoomPlace } from '../../people/room'
import {
  fridge,
  kitchenHood,
  kitchenIsland,
  lifted,
  ovens,
  plates,
  pots,
  wallScreen,
} from '../furniture'
import type { FurnitureSet } from './set'

/** The height of the lower edge of the hood. */
const HOOD = 2.15

/** A long worktop with a stove in the middle, and fridges and ovens at the back. */
export const kitchen: FurnitureSet = {
  furnish: ({ width, depth, floor, ceiling, put, hang, putAtWall, seat, visit }) => {
    if (width < 2.8 || depth < 3.4) return []
    put(fridge, 0.75, 0.45)
    visit(0.75, 1.3, Math.PI)
    if (width >= 3.4) {
      put(ovens, 2.2, 0.42)
      visit(2.3, 1.25, Math.PI)
    }
    const long = Math.min(5, depth - 3)
    if (long < 0.8) return [cook(seat(width / 2, depth / 2, 0, 'standing'))]
    const [x, z] = [width / 2, 1.9 + (depth - 1.9) / 2]
    put(kitchenIsland(long), x, z)
    put(pots, x, z)
    if (long > 3) {
      for (const [dx, dz] of [
        [0.15, 0.36],
        [-0.2, 0.36],
        [0.1, 0.43],
      ] as const) {
        put(lifted(plates, 0.936), x + dx, z + dz * long)
      }
    }
    const above = ceiling - floor - HOOD
    if (above > 0.5) hang(kitchenHood(Math.min(2.4, long), above), x, z)
    putAtWall(wallScreen(1.2, 0.7), 'left', 1.2, 0.06)
    // From the edge of the worktop
    const aside = 0.55 + 0.27
    return [
      { ...cook(seat(x - aside, z - 0.1, Math.PI / 2, 'working')), isFirst: true },
      { ...cook(seat(x + aside, z + long * 0.3, -Math.PI / 2, 'working')), isFirst: true },
      ...(long > 3 ? [cook(seat(x - aside, z + long * 0.36, Math.PI / 2, 'working'))] : []),
    ]
  },
}

const cook = (place: RoomPlace): RoomPlace => ({ ...place, isCook: true })

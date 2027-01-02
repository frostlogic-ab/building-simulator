import type { RoomPlace } from '../../people/room'
import { PRODUCTS } from '../goods'
import { entranceMat, selfCheckout, till, TILL, trolley } from '../store-furniture'
import { putFlowers, putOffer } from './stock'
import type { FurnitureSet, Space } from './set'

/** From one checkout to the next. */
const ROW = 2.3
/** Free in front of the doors into the building, on both sides of their middle. */
const AT_DOORS = 4
const SELF = { rowsApart: 1.4, columns: 2, columnsApart: 1.5 }
const HALF = Math.PI / 2

/** Checkouts behind the doors, others where people scan their goods themselves, flowers and trolleys. */
export const checkouts: FurnitureSet = {
  furnish: (space) => {
    const { width, depth, entrance, put, isClear } = space
    if (width < 6 || depth < 6) return []
    const [x0, z0] = [entrance?.x ?? 0, entrance?.z ?? depth / 2]
    const isLeft = x0 < width / 2
    /** So far into the room from the wall with the doors. */
    const inside = (away: number) => (isLeft ? away : width - away)
    if (entrance) put(entranceMat(2.6, Math.min(4, entrance.width)), inside(1.5), z0)

    const seats = putTills(space, inside(width - 1.9 - TILL.length / 2), z0 - AT_DOORS)
    for (let z = z0 + AT_DOORS + 2; z < depth - 1.4; z += SELF.rowsApart) {
      for (let i = 0; i < SELF.columns; i++) {
        const x = inside(width - 2.6 - i * SELF.columnsApart)
        if (isClear(x, z, 0.5, 0.7)) put(selfCheckout, x, z, i === 0 ? HALF : -HALF)
      }
    }
    // Inside the doors, on both sides of them
    if (isClear(inside(1.7), z0 + AT_DOORS + 0.6, 1.8, 1.8)) {
      putFlowers(space, [inside(1.7), z0 + AT_DOORS + 0.6])
    }
    const offers = Math.floor((depth - z0 - AT_DOORS - 4) / 2.6)
    for (let i = 0; i < offers; i++) {
      const at = [inside(1.7), z0 + AT_DOORS + 3.4 + i * 2.6] as const
      if (isClear(...at, 1.2, 0.8))
        putOffer(space, at, i % 2 === 0 ? PRODUCTS.house : PRODUCTS.drink)
    }
    for (let row = 0; row < 2; row++) {
      for (let i = 0; i < 12; i++) {
        const [x, z] = [inside(0.9 + row * 0.75), z0 - AT_DOORS - 1 - i * 0.28]
        if (z > 1 && isClear(x, z, 0.5, 0.9)) put(trolley, x, z)
      }
    }
    return seats
  },
}

/** Checkouts behind each other, from `front` to the back. Gives where those who work there sit. */
function putTills({ put, isClear, seat }: Space, x: number, front: number): RoomPlace[] {
  const seats: RoomPlace[] = []
  for (let z = front; z > 2.4; z -= ROW) {
    if (!isClear(x, z - 0.2, TILL.length, 1.4)) continue
    put(till, x, z)
    seats.push({ ...seat(x - 0.35, z - 0.64, 0, 'desk'), isFirst: seats.length < 3 })
  }
  return seats
}

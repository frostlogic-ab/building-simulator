import { type Product, PRODUCTS } from '../goods'
import { BREAD_WALL, GONDOLA, PRODUCE } from '../store-furniture'
import type { FurnitureSet, Space } from './set'
import { putBreadWall, putGondola, putOffer, putProduce } from './stock'

/** From one row of shelves to the next: the shelves, and an aisle for two with trolleys. */
const AISLE = 2.9
/** The longest row of shelves without a way through, and how wide that is. */
const [LONGEST, THROUGH] = [8, 2]
/** Free in front of the first and behind the last one. */
const [FROM_BACK, FROM_FRONT] = [2.2, 4.4]
/** From one table with fruit to the next. */
const TABLE = { x: 3.9, z: 3.3 }
/** From equipment, such as an island with frozen food, to the nearest shelves. */
const AT_EQUIPMENT = 1.6

const DRY: readonly Product[] = PRODUCTS.dry
const HOUSE: readonly Product[] = PRODUCTS.house

/** Fruit and vegetables on the left, rows of shelves beside them, and offers in front. */
export const shopFloor: FurnitureSet = {
  furnish: (space) => {
    const { width, depth } = space
    const fruit = width > 20 ? 2 : width > 10 ? 1 : 0
    for (let i = 0, z = 2.6; z < depth - 2.6; i++, z += TABLE.z) {
      for (let column = 0; column < fruit; column++) {
        const x = 2.6 + column * TABLE.x
        if (!space.isClear(x, z, PRODUCE.width + 0.6, PRODUCE.depth + 0.6)) continue
        putProduce(space, [x, z], (i * fruit + column) * 5)
      }
    }
    const start = fruit * TABLE.x + 2.6
    putRows(space, start)
    putOffers(space, start)
    return []
  },
}

/** Rows of shelves that go away from the viewer, so that every aisle can be seen to its end. */
function putRows(space: Space, start: number): void {
  const { width, depth } = space
  const long = depth - FROM_BACK - FROM_FRONT
  if (long < 2) return
  const count = Math.ceil((long + THROUGH) / (LONGEST + THROUGH))
  const length = (long + THROUGH) / count - THROUGH
  let row = 0
  for (let x = start; x < width - 2;) {
    const around = GONDOLA.width + 2 * AT_EQUIPMENT
    if (!space.isClear(x, FROM_BACK + long / 2, around, long + 1)) {
      x += 0.3
      continue
    }
    const goods = row % 3 === 2 ? [HOUSE, DRY] : row % 3 === 1 ? [DRY, HOUSE] : [DRY, DRY]
    for (let i = 0; i < count; i++) {
      const z = FROM_BACK + length / 2 + i * (length + THROUGH)
      putGondola(space, [x, z], length, [goods[0] ?? DRY, goods[1] ?? DRY])
    }
    row += 1
    x += AISLE
  }
}

/** Pallets in the wide aisle along the front, two and two. */
function putOffers(space: Space, start: number): void {
  const { width, depth } = space
  const kinds: readonly (readonly Product[])[] = [PRODUCTS.drink, PRODUCTS.house, PRODUCTS.dry]
  for (let i = 0, x = start; x < width - 3; i++, x += 2 * AISLE) {
    for (const aside of [0, 1.5]) {
      if (!space.isClear(x + aside, depth - 1.9, 1.3, 1)) continue
      putOffer(space, [x + aside, depth - 1.9], kinds[i % kinds.length] ?? DRY)
    }
  }
}

/** Offers between the cabinets along the walls, and bread where there is room for it. */
export const coldAisle: FurnitureSet = {
  furnish: (space) => {
    const { width, depth } = space
    for (let x = 4, i = 0; x < width - 4; x += 5.4, i++) {
      if (!space.isClear(x, depth / 2, 3, 2)) continue
      for (const aside of [-0.7, 0.7]) {
        putOffer(space, [x + aside, depth / 2], i % 2 === 0 ? PRODUCTS.drink : PRODUCTS.dry)
      }
    }
    // Nearest to where it is baked.
    const wide = BREAD_WALL.width + 0.1
    let placed = 0
    for (let x = width - 3; x > wide && placed < 3; x -= 0.25) {
      if (!space.isClear(x, depth - 0.5, wide + 1, 0.9)) continue
      putBreadWall(space, [x, depth - 0.45])
      placed += 1
      x -= wide - 0.25
    }
    return []
  },
}

import type { Furniture } from '../furniture'
import { boxesOnPallet, PALLET, palletTruck, RACK } from '../store-furniture'
import type { FurnitureSet, Space } from './set'
import { putRack } from './stock'

/** Between two racks, for a pallet truck. */
const AISLE = 2.2
/** Free at the front and at the back of the racks. */
const ENDS = 1.2

/** Some pallets with more and with higher boxes than others. */
const STACKS = [
  [4, 0.32],
  [3, 0.36],
  [5, 0.26],
  [4, 0.34],
  [5, 0.3],
  [3, 0.4],
] as const
const stack = (index: number): Furniture => {
  const [layers, height] = STACKS[index % STACKS.length] ?? STACKS[0]
  return boxesOnPallet(layers, height, index % STACKS.length)
}

/** Racks with boxes along both walls, and back to back between them. */
export const dryStorage: FurnitureSet = {
  furnish: (space) => {
    const { width, depth } = space
    const length = Math.min(depth - 2 * ENDS, 12)
    if (length < 1 || width < 2) return []
    const put = (x: number, side: 1 | -1) => {
      if (space.isClear(x, depth / 2, RACK.depth, length))
        putRack(space, [x, depth / 2], length, side)
    }
    const edge = RACK.depth / 2 + 0.06
    put(edge, 1)
    put(width - edge, -1)
    // Two racks with their backs together, as often as there is room for them and two aisles.
    const pair = 2 * RACK.depth + 0.06
    const free = width - 2 * (2 * edge)
    const count = Math.max(0, Math.floor((free - AISLE) / (pair + AISLE)))
    const gap = (free - count * pair) / (count + 1)
    for (let i = 0; i < count; i++) {
      const middle = 2 * edge + gap + pair / 2 + i * (pair + gap)
      put(middle - RACK.depth / 2 - 0.03, -1)
      put(middle + RACK.depth / 2 + 0.03, 1)
    }
    return []
  },
}

/** Pallets along the walls, and a truck to move them. */
export const goodsReception: FurnitureSet = {
  furnish: (space) => {
    const { width, depth, put, isClear } = space
    if (width < 2) return []
    let index = 0
    for (let z = 1.2; z < depth - 0.8; z += 1.9) {
      // Close to the left wall, and now and then also to the other one.
      const places = [PALLET.width / 2 + 0.15, ...(index % 3 === 0 ? [width - 0.85] : [])]
      for (const x of places) {
        if (isNearGoodsDoor(space, z) && x > width / 2) continue
        if (isClear(x, z, PALLET.width, PALLET.depth + 0.2)) put(stack(index), x, z)
      }
      index += 1
    }
    const truck = space.goodsDoor ?? depth / 2
    if (isClear(width * 0.66, truck + 2.6, 0.8, 1.6))
      put(palletTruck, width * 0.66, truck + 2.6, 0.4)
    return []
  },
}

const isNearGoodsDoor = ({ goodsDoor }: Space, z: number): boolean =>
  goodsDoor !== null && Math.abs(goodsDoor - z) < 3

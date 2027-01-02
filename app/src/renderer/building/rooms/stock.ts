import type { Matrix4 } from 'three/webgpu'
import { BREAD, fillShelf, FRUIT, type Goods, placeAt, type Product, PRODUCTS } from '../goods'
import {
  BREAD_WALL,
  breadWall,
  CRATES,
  END,
  endDisplay,
  FLOWERS,
  flowerStand,
  gondola,
  GONDOLA,
  gondolaDepth,
  PALLET,
  pallet,
  PRODUCE,
  produceTable,
  RACK,
  storageRack,
} from '../store-furniture'
import type { Space } from './set'

/** Where things stand in a room: metres from its left, and from its back. */
type Spot = readonly [x: number, z: number]

/** Gives the places around a piece of furniture at this spot, from its middle on the floor. */
function around({ from }: Space, [x, z]: Spot, turn = 0) {
  const own = placeAt([from[0] + x, from[1], from[2] + z], turn)
  return (at: readonly [number, number, number], more = 0, tilt = 0, size = 1): Matrix4 =>
    placeAt(at, more, tilt, [size, size, size]).premultiply(own)
}

const goodsOf = ({ furnishing }: Space): Goods => furnishing.goods

const HALF = Math.PI / 2

/** Shelves along z, with goods on both sides and an offer at the end that looks to the front. */
export function putGondola(
  space: Space,
  spot: Spot,
  length: number,
  [left, right]: readonly [readonly Product[], readonly Product[]],
): void {
  const [x, z] = spot
  space.put(gondola(length), x, z)
  const at = around(space, spot)
  for (const [side, products] of [
    [-1, left],
    [1, right],
  ] as const) {
    for (let i = 0; i < GONDOLA.shelves; i++) {
      const depth = gondolaDepth(i)
      const shelf = at(
        [side * (0.02 + depth / 2), GONDOLA.lowest + i * GONDOLA.step + 0.012, 0],
        side * HALF,
      )
      fillShelf(goodsOf(space), shelf, [length - 0.12, 0.3, depth], products, space.random, {
        isTop: i === GONDOLA.shelves - 1,
      })
    }
  }
  const end: Spot = [x, z + length / 2 + 0.28]
  space.put(endDisplay, ...end)
  const atEnd = around(space, end)
  const offer = pick(space, [...left, ...right])
  for (let i = 0; i < END.shelves; i++) {
    const shelf = atEnd([0, END.lowest + i * END.step + 0.01, 0])
    fillShelf(goodsOf(space), shelf, [0.92, 0.36, 0.4], offer, space.random, {
      gaps: 0.02,
      run: 9,
      isTop: i === END.shelves - 1,
    })
  }
}

/** One of them, in a list. */
const pick = ({ random }: Space, products: readonly Product[]): Product[] => {
  const one = products[Math.floor(random() * products.length)]
  return one ? [one] : []
}

/** A pallet with one product, that can be taken from both sides. */
export function putOffer(space: Space, spot: Spot, products: readonly Product[], turn = 0): void {
  space.put(pallet, ...spot, turn)
  const at = around(space, spot, turn)
  const offer = pick(space, products)
  for (let i = 0; i < 3; i++) {
    for (const side of [0, Math.PI]) {
      const shelf = at([0, PALLET.top + i * 0.29, side === 0 ? 0.2 : -0.2], side)
      fillShelf(goodsOf(space), shelf, [1.16, 0.285, 0.38], offer, space.random, {
        gaps: 0,
        run: 12,
        rows: 1,
      })
    }
  }
}

/** Fruit and vegetables in crates. `first` says which ones. */
export function putProduce(space: Space, spot: Spot, first: number): void {
  const { random } = space
  space.put(produceTable, ...spot)
  const at = around(space, spot)
  CRATES.forEach(({ x, y, z, tilt }, i) => {
    const [colour, radius] = FRUIT[(first + i) % FRUIT.length] ?? ['#cf2f25', 0.075]
    const crate = at([x, y, z], 0, tilt)
    const [columns, rows] = [
      Math.floor((PRODUCE.crate.width - 0.04) / (2 * radius)),
      Math.floor((PRODUCE.crate.depth - 0.04) / (2 * radius)),
    ]
    for (let layer = 0; layer < 2; layer++) {
      for (let a = 0; a < columns - layer; a++) {
        for (let b = 0; b < rows - layer; b++) {
          if (layer > 0 && random() < 0.25) continue
          const ball = placeAt(
            [
              (a - (columns - layer - 1) / 2) * 2 * radius,
              0.07 - radius * 0.3 + layer * radius * 1.4,
              (b - (rows - layer - 1) / 2) * 2 * radius,
            ],
            random() * 6,
            0,
            [2 * radius, 2 * radius * (0.85 + random() * 0.15), 2 * radius],
          )
          goodsOf(space).put('ball', ball.premultiply(crate), colour)
        }
      }
    }
  })
}

/** Loaves on shelves that lean to the front. */
export function putBreadWall(space: Space, spot: Spot, turn = 0): void {
  const { random } = space
  space.put(breadWall, ...spot, turn)
  const at = around(space, spot, turn)
  for (let i = 0; i < BREAD_WALL.shelves; i++) {
    const isLong = i % 2 === 1
    const board = at([0, BREAD_WALL.lowest + i * BREAD_WALL.step, 0], 0, BREAD_WALL.tilt)
    for (let k = 0; k < 19; k++) {
      const x = -2.05 + k * 0.226
      if (random() < 0.1 || Math.abs(x) < 0.09) continue
      for (const z of isLong ? [0] : [-0.14, 0.15]) {
        putLoaf(
          space,
          placeAt([x, 0, z], random() * 0.4 - 0.2).premultiply(board),
          isLong ? 0.42 : 0.24,
        )
      }
    }
  }
}

function putLoaf(space: Space, place: Matrix4, length: number): void {
  const colour = BREAD[Math.floor(space.random() * BREAD.length)] ?? BREAD[0]
  goodsOf(space).put('bag', place.multiply(placeAt([0, 0, 0], 0, 0, [0.17, 0.12, length])), colour)
}

/** Loaves on a table or a tray, side by side along x. */
export function putLoaves(
  space: Space,
  spot: Spot,
  height: number,
  {
    count,
    width,
    length = 0.36,
    turn = 0,
  }: { count: number; width: number; length?: number; turn?: number },
): void {
  const at = around(space, spot, turn)
  for (let i = 0; i < count; i++) {
    const x = ((i + 0.5) / count - 0.5) * width
    putLoaf(space, at([x, height, 0], space.random() * 0.3 - 0.15), length)
  }
}

const BLOSSOMS = [
  ['#e8b7c4', '#d9476a'],
  ['#f3d04a', '#ef8f2f'],
  ['#f6f3ea', '#b98fd0'],
] as const

/** Flowers in pots. */
export function putFlowers(space: Space, spot: Spot, turn = 0): void {
  space.put(flowerStand, ...spot, turn)
  const at = around(space, spot, turn)
  FLOWERS.forEach(({ x, y, z }, i) => {
    const colours = BLOSSOMS[i % BLOSSOMS.length] ?? BLOSSOMS[0]
    for (let k = 0; k < 9; k++) {
      const [angle, out] = [k * 2.4, 0.05 + k * 0.018]
      const blossom = at(
        [x + Math.cos(angle) * out, y + 0.38 + (k % 3) * 0.03, z + Math.sin(angle) * out],
        angle,
        0,
        0.085,
      )
      goodsOf(space).put('ball', blossom, colours[k % 2] ?? '#ffffff')
    }
  })
}

/** A rack along z with boxes, that are taken from the side that `side` says: 1 is the right one. */
export function putRack(space: Space, spot: Spot, length: number, side: 1 | -1): void {
  space.put(storageRack(length), ...spot)
  const at = around(space, spot)
  for (let i = 0; i < RACK.shelves; i++) {
    const shelf = at([0, RACK.lowest + 0.02 + i * RACK.step, 0], side * HALF)
    const high = i === RACK.shelves - 1 ? 0.42 : 0.56
    fillShelf(goodsOf(space), shelf, [length - 0.1, high, 0.56], PRODUCTS.stored, space.random, {
      rows: 1,
      gaps: 0.16,
    })
  }
}

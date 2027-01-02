import { CylinderGeometry, Matrix4, PlaneGeometry, TorusGeometry } from 'three/webgpu'
import { fillShelf, type Goods, placeAt, type Product, PRODUCTS } from '../building/goods'
import { box, cylinder, type Parts, type Point, roundedBox } from '../scene/geometry'
import type { Assembly } from './assembly'
import { KINDS } from './cold-goods'
import type { Extent } from './parts/part'
import { ALONG_Z, count, QUARTER } from './parts/shapes'

/** A way of the air, seen from the side: how high and how far to the front it is, in metres. */
export type AirWay = readonly (readonly [y: number, z: number])[]

/** The doors or the lids. Number 0 is on the left. */
export interface Leaves {
  /** Whether each turns around its left edge, or slides over the one beside it. */
  readonly moves: 'turn' | 'slide'
  readonly count: number
  /** Where the left edge of a leaf is. */
  at(i: number): Point
  /** How far one slides, in metres. */
  readonly wide: number
  /** Draws one of them, from its left edge. */
  draw(parts: Parts): void
}

/** What makes one cabinet differ from another. Everything else is the same in `createCabinet`. */
export interface CabinetLook {
  /** Draws what does not move, and what turns to glass when the cabinet is opened. */
  body(it: Assembly): void
  /** Puts the goods where they stand. */
  stock(goods: Goods, random: () => number): void
  readonly leaves: Leaves
  /** The blind of a cabinet that can be open: the middle of its top edge, and how far it comes down. */
  readonly blind?: { readonly at: Point; readonly high: number }
  readonly coil: { readonly at: Point; readonly room: Extent }
  readonly fans: { readonly y: number; readonly z: number; readonly radius: number }
  /** Where melted frost lands, and where it leaves. */
  readonly tray: { readonly y: number; readonly z: number; readonly deep: number }
  /** Where a pipe comes down when it comes from above: its height, and how far it is to the front. */
  readonly inlet: { readonly y: number; readonly z: number; readonly atEnds: boolean }
  /** The lamp and the screen beside it. An island has none that fits. */
  readonly lamp: Point
  readonly screen?: Point
  /** Where the mark stands for goods that are too warm. */
  readonly mark: Point
  readonly senses: { readonly air: Point; readonly goods: Point; readonly door: Point }
  /** The air to the coil, from the fans on, and down in front of the goods. */
  readonly air: { readonly toCoil: AirWay; readonly up: AirWay; readonly down: AirWay }
  /** Where cold air falls out, and along the floor from there. */
  readonly spills: AirWay
}

/** What decides how a cabinet looks. */
export interface CabinetSizes {
  readonly width: number
  readonly height: number
  readonly depth: number
  /** The number of the goods in it. */
  readonly goods: number
  readonly doors: number
  /** Whether its doors can be taken off. */
  readonly canBeOpen: boolean
  readonly hasDoors: boolean
  /** Whether rods melt its frost. Such a cabinet is colder than 0 °C. */
  readonly isFreezer: boolean
  /** Whether it makes its own cold. */
  readonly hasCompressor: boolean
}

/** Lower than this, one looks into it from above, and lower than the other, over it. */
const [ISLAND, COUNTER] = [1.05, 1.7]

/** How a cabinet of this size looks. Its height tells what it is, and no name does. */
export function lookFor(sizes: CabinetSizes): CabinetLook {
  if (sizes.height < ISLAND) return island(sizes)
  if (sizes.height < COUNTER) return counter(sizes)
  return tall(sizes)
}

const STANDS: Readonly<Record<number, readonly Product[]>> = {
  [KINDS.fish]: PRODUCTS.fish,
  [KINDS.meat]: PRODUCTS.meat,
  [KINDS.dairy]: PRODUCTS.dairy,
  [KINDS.frozen]: PRODUCTS.frozen,
}

/** The space for the valve to the left of the coil, and for the pipe to its right. */
const [LEFT, RIGHT] = [0.34, 0.14]

const coilOf = (width: number, y: number, z: number, high: number, deep: number) => ({
  at: [(LEFT - RIGHT) / 2, y, z] as const,
  room: { length: width - LEFT - RIGHT, height: high, width: deep },
})

/** A sheet of glass that looks to the front. Two faces of a box would hide twice as much. */
const pane = (width: number, height: number) => new PlaneGeometry(width, height)

const SHELVES = 5
/** How thick the sides of a cabinet are, and its back. */
const [SIDE, BACK] = [0.045, 0.05]

/** A cabinet as high as a person, with shelves behind glass or behind nothing but cold air. */
function tall(sizes: CabinetSizes): CabinetLook {
  const { width: w, height: h, depth: d, isFreezer, hasCompressor, canBeOpen } = sizes
  // The machine of a cabinet with its own compressor needs more room under the goods.
  const deck = hasCompressor ? 0.54 : isFreezer ? 0.4 : 0.44
  const header = hasCompressor ? 0.34 : isFreezer ? 0.24 : 0.17
  const [front, back] = [d / 2, -d / 2]
  const ceiling = h - header + 0.01
  const step = (ceiling - deck) / SHELVES
  const inner = back + BACK + 0.01
  /** Where the doors are, or would be. */
  const face = isFreezer ? front - 0.05 : front - 0.01
  const doorHigh = ceiling - deck - 0.02
  const each = (w - 0.06) / sizes.doors
  const deepOf = (i: number) => (i === 0 ? d - 0.3 : d - 0.4 - i * 0.03 - (isFreezer ? 0.04 : 0))
  const products: readonly (readonly Product[])[] = hasCompressor
    ? [PRODUCTS.drink]
    : isFreezer
      ? [PRODUCTS.frozen]
      : canBeOpen && !sizes.hasDoors && sizes.goods === KINDS.dairy
        ? [PRODUCTS.fresh, PRODUCTS.drink, PRODUCTS.drink, PRODUCTS.drink, PRODUCTS.drink]
        : [STANDS[sizes.goods] ?? PRODUCTS.dairy]
  // Above the goods with its own compressor, below them otherwise
  const coilAt = hasCompressor ? h - header / 2 - 0.01 : (0.14 + deck) / 2
  const coilHigh = hasCompressor ? header - 0.12 : deck - 0.2

  return {
    body(it) {
      const { still, doors } = it
      const trim = isFreezer || hasCompressor ? 'dark' : 'dark'
      const sides = isFreezer ? 'casing' : 'white'
      still.add('black', box(w, 0.1, d - 0.1), [0, 0.05, 0])
      still.add('galvanised', box(w - 0.02, 0.015, d - 0.06), [0, 0.107, 0])
      still.add('coldPanel', box(w - 2 * SIDE, 0.02, d - 0.12), [0, deck, 0])
      still.add('coldPanel', box(w, h - 0.12, BACK), [0, (h + 0.1) / 2, back + BACK / 2])
      // What can be opened: the panel in front of the coil, and both sides
      doors.add(trim, roundedBox(w, deck - 0.12, 0.03, 0.012), [0, (deck + 0.1) / 2, front - 0.015])
      for (const side of [-1, 1]) {
        doors.add(sides, box(SIDE, h - 0.14, d - 0.04), [
          side * (w / 2 - SIDE / 2),
          h / 2 + 0.03,
          0,
        ])
      }
      still.add('steel', box(w, 0.05, 0.02), [0, deck - 0.02, front + 0.005])
      still.add('black', box(w - 0.12, 0.012, 0.05), [0, deck + 0.012, front - 0.08])
      if (hasCompressor) {
        // Warm air leaves through the grille in front of the condenser.
        for (const i of count(7)) {
          doors.add('black', box(w - 0.2, 0.014, 0.006), [0, 0.18 + i * 0.045, front + 0.002])
        }
      }
      // The top, with the light under it
      const top = hasCompressor ? doors : still
      top.add(trim, roundedBox(w, header, 0.03, 0.012), [0, h - header / 2, front - 0.015])
      still.add(trim, box(w, 0.03, d - 0.02), [0, h - 0.015, -0.01])
      still.add('coldPanel', box(w - 0.1, 0.014, d - 0.16), [0, ceiling, 0])
      if (isFreezer) {
        for (const i of count(sizes.doors + 1)) {
          const x = -w / 2 + 0.03 + i * each
          still.add('dark', box(0.06, doorHigh + 0.04, 0.05), [
            x,
            deck + 0.02 + doorHigh / 2,
            face - 0.05,
          ])
          if (i === sizes.doors) continue
          still.add('strip', box(0.018, doorHigh - 0.1, 0.02), [
            x + 0.045,
            deck + 0.02 + doorHigh / 2,
            face - 0.06,
          ])
        }
      } else {
        still.add('strip', box(w - 0.14, 0.03, 0.05), [0, ceiling - 0.02, front - 0.12])
      }
      for (const i of count(SHELVES)) {
        if (i === 0) continue
        const [y, deep] = [deck + 0.02 + i * step, deepOf(i)]
        const z = inner + deep / 2
        still.add('coldPanel', box(w - 0.1, 0.018, deep), [0, y - 0.01, z])
        still.add('white', box(w - 0.1, 0.045, 0.012), [0, y - 0.005, z + deep / 2 + 0.006])
        if (!isFreezer) {
          still.add('strip', box(w - 0.14, 0.012, 0.018), [0, y - 0.027, z + deep / 2 - 0.03])
        }
      }
    },
    stock(goods, random) {
      for (const i of count(SHELVES)) {
        const deep = deepOf(i)
        const shelf = placeAt([0, deck + 0.022 + i * step, inner + deep / 2])
        const these = products[i % products.length] ?? PRODUCTS.dairy
        fillShelf(goods, shelf, [w - 0.14, step - 0.035, deep], these, random, { gaps: 0.03 })
      }
    },
    leaves: {
      moves: 'turn',
      count: sizes.doors,
      wide: each,
      at: (i) => [-w / 2 + 0.03 + i * each, deck + 0.02, face],
      draw(parts) {
        const wide = each - 0.014
        const frame = isFreezer ? 0.034 : 0.024
        parts.add('caseGlass', pane(wide - 0.02, doorHigh), [wide / 2, doorHigh / 2, 0])
        for (const x of [frame / 2, wide - frame / 2]) {
          parts.add('aluminium', box(frame, doorHigh, 0.03), [x, doorHigh / 2, 0])
        }
        for (const y of [0.012, doorHigh - 0.012]) {
          parts.add('aluminium', box(wide, 0.025, 0.03), [wide / 2, y, 0])
        }
        const handle = [wide - 0.06, doorHigh / 2, 0.045] as const
        parts.add(isFreezer ? 'steel' : 'black', cylinder(0.011, 0.5, 8), handle)
        for (const y of [-0.2, 0.2]) {
          const arm = [handle[0], handle[1] + y, 0.03] as const
          parts.add('black', cylinder(0.006, 0.03, 6), arm, ALONG_Z)
        }
      },
    },
    ...(canBeOpen && {
      blind: { at: [0, ceiling - 0.03, front - 0.06] as const, high: ceiling - deck - 0.06 },
    }),
    coil: coilOf(w, coilAt, hasCompressor ? 0.02 : 0.08, coilHigh, Math.min(0.36, d * 0.38)),
    fans: {
      y: coilAt,
      z: hasCompressor ? front - 0.14 : back + 0.17,
      radius: Math.min(0.13, coilHigh / 2 + 0.01),
    },
    tray: {
      y: hasCompressor ? ceiling + 0.03 : 0.13,
      z: hasCompressor ? 0.02 : 0.08,
      deep: d * 0.46,
    },
    inlet: { y: h, z: back + 0.09, atEnds: false },
    lamp: [w / 2 - 0.12, h - header / 2 + 0.01, front + 0.004],
    screen: [w / 2 - 0.3, h - header / 2 + 0.01, front + 0.002],
    mark: [0, h + 0.02, front - 0.08],
    senses: {
      air: [-w * 0.24, ceiling - 0.1, front - 0.1],
      goods: [w * 0.12, h * 0.54, 0.1],
      door: [w * 0.3, h * 0.66, front],
    },
    air: hasCompressor
      ? {
          toCoil: [
            [deck + 0.06, front - 0.14],
            [deck + 0.05, 0],
            [deck + 0.14, inner + 0.03],
            [ceiling - 0.05, inner + 0.02],
            [coilAt, inner + 0.08],
            [coilAt, 0.06],
          ],
          up: [
            [coilAt, 0.06],
            [coilAt, front - 0.13],
          ],
          down: [
            [coilAt - 0.06, front - 0.1],
            [ceiling - 0.1, front - 0.08],
            [h * 0.55, front - 0.09],
            [deck + 0.08, front - 0.1],
          ],
        }
      : {
          toCoil: [
            [deck + 0.02, front - 0.08],
            [coilAt + 0.02, front - 0.1],
            [coilAt, 0.08],
            [coilAt, back + 0.24],
          ],
          up: [
            [coilAt, back + 0.24],
            [deck + 0.05, inner + 0.03],
            [h * 0.55, inner + 0.02],
            [ceiling - 0.05, inner + 0.05],
            [ceiling - 0.05, front - 0.26],
          ],
          down: [
            [ceiling - 0.05, front - 0.26],
            [ceiling - 0.1, front - 0.08],
            [h * 0.55, front - 0.07],
            [deck + 0.1, front - 0.08],
            [deck - 0.02, front - 0.1],
          ],
        },
    spills: [
      [1, front + 0.03],
      [0.36, front + 0.16],
      [0.12, front + 0.8],
      [0.08, front + 1.8],
    ],
  }
}

/** The shape of a part of a pipe along x, which begins at the front and goes up and back. */
const curved = (radius: number, length: number, from: number, angle: number) =>
  new CylinderGeometry(radius, radius, length, 20, 1, true, from, angle)

/** A counter with trays behind curved glass. The doors are at the back, for those who sell. */
function counter({ width: w, height: h, depth: d, doors, goods: kind }: CabinetSizes): CabinetLook {
  const [front, back] = [d / 2, -d / 2]
  const table = 0.78
  const each = (w - 0.06) / doors
  const doorHigh = h - 0.14 - table
  // The glass goes from the front edge of the table up to the front edge of the board on top.
  const glass = {
    y: table - 0.04,
    z: -0.1,
    radius: Math.min(front + 0.06, h - 0.12 - table + 0.04),
  }
  return {
    body({ still, doors: panels }) {
      still.add('black', box(w, 0.12, d - 0.2), [0, 0.06, -0.02])
      panels.add('plank', roundedBox(w, table - 0.15, 0.04, 0.012), [
        0,
        (table + 0.11) / 2,
        front - 0.08,
      ])
      still.add('galvanised', box(w, table - 0.15, 0.03), [0, (table + 0.11) / 2, back + 0.06])
      for (const side of [-1, 1]) {
        const x = side * (w / 2 - 0.02)
        panels.add('plank', box(0.04, table - 0.15, d - 0.14), [x, (table + 0.11) / 2, -0.01])
        still.add(
          'caseGlass',
          pane(d * 0.62, h - table - 0.14),
          [x, (h + table) / 2 - 0.07, -0.12],
          [0, QUARTER, 0],
        )
      }
      // The edge of the table goes around the tub with the trays.
      for (const z of [front - 0.06, back + 0.05])
        still.add('steel', box(w, 0.05, 0.1), [0, table, z])
      for (const side of [-1, 1])
        still.add('steel', box(0.05, 0.05, d - 0.08), [side * (w / 2 - 0.025), table, 0])
      still.add('coldPanel', box(w - 0.1, 0.02, d - 0.24), [0, 0.83, 0.01], [0.1, 0, 0])
      still.add('steel', box(w, 0.04, 0.36), [0, h - 0.1, back + 0.2])
      still.add('strip', box(w - 0.12, 0.02, 0.04), [0, h - 0.13, back + 0.34])
      still.add(
        'caseGlass',
        curved(glass.radius, w - 0.02, 0, QUARTER),
        [0, glass.y, glass.z],
        [0, 0, QUARTER],
      )
      for (const side of [-1, 0, 1]) {
        const ring = new TorusGeometry(glass.radius, 0.007, 6, 16, QUARTER)
        still.add('aluminium', ring, [side * (w / 2 - 0.012), glass.y, glass.z], [0, -QUARTER, 0])
      }
      for (const x of trays(w))
        still.add('steel', box(0.36, 0.035, 0.68), [x, 0.855, 0.02], [0.1, 0, 0])
    },
    stock: (goods, random) => {
      for (const [i, x] of trays(w).entries())
        fillTray(goods, x, 0.875, i, kind === KINDS.fish, random)
    },
    leaves: {
      moves: 'slide',
      count: doors,
      wide: each - 0.03,
      at: (i) => [-w / 2 + 0.03 + i * each, table + 0.03, back + 0.045 + (i % 2) * 0.022],
      draw(parts) {
        const wide = each + 0.01
        parts.add('caseGlass', pane(wide, doorHigh - 0.03), [wide / 2, doorHigh / 2, 0])
        for (const x of [0.012, wide - 0.012]) {
          parts.add('aluminium', box(0.024, doorHigh, 0.018), [x, doorHigh / 2, 0])
        }
        for (const y of [0.01, doorHigh - 0.01]) {
          parts.add('aluminium', box(wide, 0.02, 0.018), [wide / 2, y, 0])
        }
      },
    },
    coil: coilOf(w, 0.38, 0.06, 0.3, 0.36),
    fans: { y: 0.38, z: back + 0.24, radius: 0.13 },
    tray: { y: 0.15, z: 0.06, deep: 0.5 },
    inlet: { y: h - 0.08, z: back + 0.1, atEnds: false },
    lamp: [w / 2 - 0.2, 0.64, front - 0.056],
    screen: [w / 2 - 0.38, 0.64, front - 0.058],
    mark: [0, h - 0.07, back + 0.24],
    senses: {
      air: [-w * 0.28, h - 0.2, 0.05],
      goods: [w * 0.06, 0.95, 0.16],
      door: [w * 0.3, (h + table) / 2, back + 0.05],
    },
    air: {
      toCoil: [
        [table + 0.06, front - 0.16],
        [0.5, front - 0.16],
        [0.38, 0.06],
        [0.38, back + 0.3],
      ],
      up: [
        [0.38, back + 0.3],
        [table, back + 0.14],
        [h - 0.22, back + 0.16],
      ],
      down: [
        [h - 0.22, back + 0.16],
        [h - 0.26, 0],
        [1, front - 0.24],
        [table + 0.06, front - 0.16],
      ],
    },
    // Out through the doors at the back
    spills: [
      [0.95, back - 0.02],
      [0.4, back - 0.14],
      [0.1, back - 0.6],
      [0.08, back - 1.1],
    ],
  }
}

/** Where the trays in a counter of this width are. */
function trays(width: number): number[] {
  const fit = Math.max(1, Math.floor((width - 0.14) / 0.4))
  return count(fit).map((i) => (i - (fit - 1) / 2) * 0.4)
}

interface Piece {
  readonly shape: 'ball' | 'bag' | 'can' | 'box'
  readonly size: Point
  readonly colours: readonly string[]
  readonly beside: 2 | 3
}

/** What lies on the trays of a counter. From the 3D design. */
const SLICED: readonly Piece[] = [
  { shape: 'ball', size: [0.17, 0.12, 0.15], colours: ['#d98d84', '#c97a70'], beside: 2 },
  { shape: 'bag', size: [0.05, 0.05, 0.16], colours: ['#8e3a2a', '#a9503a', '#c98a62'], beside: 3 },
  { shape: 'can', size: [0.17, 0.09, 0.17], colours: ['#f0c65a', '#f3e3b0', '#e6a83c'], beside: 2 },
  { shape: 'box', size: [0.11, 0.035, 0.1], colours: ['#9f2f2a', '#b8453c', '#d99a8c'], beside: 3 },
  {
    shape: 'ball',
    size: [0.11, 0.07, 0.11],
    colours: ['#7fa84a', '#e4d9b4', '#d0523a', '#5c8a3a'],
    beside: 3,
  },
]
const FISH: Piece = {
  shape: 'bag',
  size: [0.13, 0.04, 0.13],
  colours: ['#ef8a63', '#f3a27e', '#cfd6d8'],
  beside: 2,
}

function fillTray(
  goods: Goods,
  x: number,
  y: number,
  tray: number,
  isFish: boolean,
  random: () => number,
): void {
  const { shape, size, colours, beside } = isFish ? FISH : (SLICED[tray % SLICED.length] ?? FISH)
  const leans = new Matrix4().makeRotationX(0.1).setPosition(x, y, 0.02)
  for (const row of count(5)) {
    for (const column of count(beside)) {
      const at: Point = [
        (column - (beside - 1) / 2) * (beside === 2 ? 0.16 : 0.115),
        0,
        -0.25 + row * 0.125,
      ]
      const colour = colours[(row * 2 + column) % colours.length] ?? '#ffffff'
      const turn = shape === 'bag' || shape === 'box' ? (random() - 0.5) * 0.3 : random() * 3
      goods.put(shape, placeAt(at, turn, 0, size).premultiply(leans), colour)
    }
  }
}

/** A low freezer with lids of curved glass that slide. One walks around it. */
function island({ width: w, height: h, depth: d, doors, goods: kind }: CabinetSizes): CabinetLook {
  const wall = 0.1
  const [edge, deck] = [h - 0.13, 0.36]
  const each = (w - 2 * wall) / doors
  const half = d / 2 - wall / 2
  // The lids are a flat arc from one long side to the other.
  const rise = h - 0.02 - (edge + 0.04)
  const radius = (half ** 2 + rise ** 2) / (2 * rise)
  const angle = Math.asin(half / radius)
  const baskets = Math.max(1, Math.round((w - 2 * wall) / 0.96))
  const basket = (w - 2 * wall) / baskets
  return {
    body({ still, doors: panels }) {
      still.add('black', box(w - 0.1, 0.12, d - 0.3), [0, 0.06, 0])
      const [high, y] = [edge - 0.12, (edge + 0.12) / 2]
      for (const side of [-1, 1]) {
        // The side with the coil behind it can be opened, and so can both ends.
        const long = side === 1 ? panels : still
        long.add('casing', roundedBox(w, high, wall, 0.03), [0, y, side * half])
        long.add('red', box(w, 0.05, 0.012), [0, edge - 0.19, side * (d / 2 + 0.002)])
        still.add('dark', box(w + 0.01, 0.05, wall + 0.03), [0, edge, side * half])
        panels.add('casing', roundedBox(wall, high, d - 0.2, 0.03), [(side * (w - wall)) / 2, y, 0])
        still.add('dark', box(wall + 0.03, 0.05, d - 0.1), [(side * (w - wall)) / 2, edge, 0])
        still.add('strip', box(w - 0.3, 0.015, 0.02), [0, edge - 0.03, side * (half - 0.065)])
      }
      still.add('coldPanel', box(w - 2 * wall, 0.02, d - 2 * wall), [0, deck, 0])
      still.add('coldPanel', box(w - 2 * wall, 0.36, 0.04), [0, deck + 0.18, 0])
      for (const i of count(baskets - 1)) {
        const x = -w / 2 + wall + (i + 1) * basket
        still.add('acrylic', box(0.012, 0.34, d - 2 * wall), [x, deck + 0.17, 0])
      }
    },
    stock(goods, random) {
      for (const i of count(baskets)) {
        for (const side of [0, 1]) {
          const x = -w / 2 + wall + (i + 0.5) * basket
          const z = (side === 0 ? 1 : -1) * (half / 2 - 0.02)
          const shelf = placeAt([x, deck + 0.012, z], side * Math.PI)
          const all = STANDS[kind] ?? PRODUCTS.frozen
          const one = all[(i + side) % all.length]
          fillShelf(goods, shelf, [basket - 0.06, 0.34, half - 0.14], one ? [one] : all, random, {
            rows: 3,
            gaps: 0.06,
            run: 12,
            isTop: true,
          })
        }
      }
    },
    leaves: {
      moves: 'slide',
      count: doors,
      wide: each - 0.03,
      at: (i) => [-w / 2 + wall + i * each, edge + 0.03 + (i % 2) * 0.016, 0],
      draw(parts) {
        const wide = each + 0.01
        // The top of a cylinder along x
        const lid = curved(radius, wide, QUARTER - angle, 2 * angle)
        parts.add('caseGlass', lid, [wide / 2, rise - radius, 0], [0, 0, QUARTER])
        for (const x of [0.01, wide - 0.01]) {
          const arc = new TorusGeometry(radius, 0.01, 5, 14, 2 * angle)
          parts.add('aluminium', arc, [x, rise - radius, 0], [QUARTER - angle, QUARTER, 0])
        }
        for (const z of [-1, 1]) {
          parts.add('aluminium', box(wide, 0.024, 0.03), [wide / 2, 0.005, z * (half - 0.02)])
        }
      },
    },
    coil: coilOf(w, 0.245, half - 0.4, 0.17, 0.4),
    fans: { y: 0.245, z: half - 0.72, radius: 0.085 },
    tray: { y: 0.145, z: half - 0.4, deep: 0.5 },
    inlet: { y: edge + 0.02, z: -half + 0.3, atEnds: true },
    lamp: [-w / 2 + 0.32, edge - 0.3, d / 2 + 0.004],
    mark: [0, h, 0],
    senses: {
      air: [-w * 0.3, edge - 0.06, 0.3],
      goods: [w * 0.12, 0.64, 0.4],
      door: [w * 0.3, h - 0.03, 0.2],
    },
    air: {
      toCoil: [
        [edge - 0.1, half - 0.09],
        [0.3, half - 0.1],
        [0.245, half - 0.4],
        [0.245, half - 0.66],
      ],
      up: [
        [0.245, half - 0.66],
        [0.25, -half + 0.12],
        [edge - 0.1, -half + 0.09],
      ],
      down: [
        [edge - 0.1, -half + 0.09],
        [edge - 0.03, -half * 0.5],
        [edge - 0.03, half * 0.5],
        [edge - 0.1, half - 0.09],
      ],
    },
    spills: [
      [edge + 0.1, half - 0.1],
      [edge - 0.1, half + 0.16],
      [0.3, half + 0.3],
      [0.08, half + 1],
    ],
  }
}

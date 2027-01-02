import { PlaneGeometry, type BufferGeometry } from 'three/webgpu'
import { box, cylinder, roundedBox, sphere, torus } from '../scene/geometry'
import type { Add, Furniture } from './furniture'

/** The size of shelves that stand free, with goods on both sides, and how far apart their boards are. */
export const GONDOLA = { width: 0.98, height: 1.72, shelves: 5, step: 0.34, lowest: 0.15 }
/** How deep a board is. The lowest one goes on further. */
export const gondolaDepth = (shelf: number): number => (shelf === 0 ? 0.46 : 0.38)

/** Shelves with two sides, along z. */
export const gondola = (length: number): Furniture => ({
  kind: `gondola ${length.toFixed(2)}`,
  make: (add) => {
    const { width, height, shelves, step, lowest } = GONDOLA
    add('dark', box(width, 0.14, length), [0, 0.07, 0])
    add('white', box(0.05, height, length), [0, height / 2, 0])
    for (const side of [-1, 1]) {
      add('white', box(width, height + 0.03, 0.04), [0, (height + 0.03) / 2, (side * length) / 2])
      for (let i = 0; i < shelves; i++) {
        const [y, depth] = [lowest + i * step, gondolaDepth(i)]
        add('white', box(depth, 0.022, length - 0.06), [side * (0.025 + depth / 2), y, 0])
        const edge = i % 3 === 1 ? 'ochre' : 'white'
        add(edge, box(0.012, 0.045, length - 0.06), [side * (0.03 + depth), y - 0.005, 0])
      }
    }
  },
})

/** What is on offer, at the end of such shelves. */
export const END = { width: 0.96, depth: 0.42, shelves: 4, step: 0.4, lowest: 0.13 }
export const endDisplay: Furniture = {
  kind: 'end display',
  make: (add) => {
    add('dark', box(END.width, 0.12, 0.5), [0, 0.06, 0])
    add('white', box(END.width, GONDOLA.height, 0.03), [0, GONDOLA.height / 2, -0.24])
    for (let i = 0; i < END.shelves; i++) {
      add('white', box(0.94, 0.02, END.depth), [0, END.lowest + i * END.step, 0])
      add('ochre', box(0.94, 0.05, 0.012), [0, END.lowest + i * END.step, END.depth / 2 + 0.006])
    }
  },
}

/** Shelves for bread, which lean towards whoever takes it. */
export const BREAD_WALL = { width: 4.4, shelves: 5, step: 0.4, lowest: 0.3, tilt: 0.13 }
export const breadWall: Furniture = {
  kind: 'bread wall',
  make: (add) => {
    const { width, shelves, step, lowest, tilt } = BREAD_WALL
    add('oak', box(width, 2.05, 0.06), [0, 1.02, -0.36])
    for (const x of [-width / 2, 0, width / 2]) add('oak', box(0.05, 2.05, 0.75), [x, 1.02, 0])
    for (let i = 0; i < shelves; i++) {
      add('oak', box(width - 0.04, 0.03, 0.66), [0, lowest - 0.02 + i * step, 0], [tilt, 0, 0])
    }
  },
}

/** A table with crates of fruit and vegetables that lean to both sides. */
export const PRODUCE = {
  width: 2.6,
  depth: 1.9,
  columns: 4,
  crate: { width: 0.6, depth: 0.42 },
  tilt: 0.3,
}
/** Where the crates are: their middle, and how they lean. */
export const CRATES = [-1, 1].flatMap((side) =>
  [0, 1].flatMap((row) =>
    Array.from({ length: PRODUCE.columns }, (_, i) => ({
      x: -0.94 + i * 0.625,
      y: 0.8 + row * 0.16,
      z: side * (0.72 - row * 0.42),
      tilt: side * PRODUCE.tilt,
    })),
  ),
)
export const produceTable: Furniture = {
  kind: 'produce table',
  make: (add) => {
    add('oak', box(PRODUCE.width - 0.1, 0.72, 0.34), [0, 0.36, 0])
    add('oak', box(PRODUCE.width, 0.04, PRODUCE.depth), [0, 0.74, 0])
    for (const { x, y, z, tilt } of CRATES) {
      const { width, depth } = PRODUCE.crate
      add('oak', box(width, 0.12, depth), [x, y, z], [tilt, 0, 0])
    }
    // The price of each side hangs over the middle.
    add('black', box(0.03, 0.6, 0.03), [0, 1.3, 0])
    add('dark', box(0.9, 0.22, 0.02), [0, 1.62, 0])
  },
}

/** A wooden pallet. */
export const PALLET = { width: 1.2, depth: 0.8, top: 0.145 }
function addPallet(add: Add): void {
  for (const x of [-0.5, 0, 0.5]) add('plank', box(0.1, 0.1, PALLET.depth), [x, 0.06, 0])
  add('plank', box(PALLET.width, 0.025, PALLET.depth), [0, 0.13, 0])
}
export const pallet: Furniture = { kind: 'pallet', make: addPallet }

/** A pallet with so many layers of boxes that are so high. */
export const boxesOnPallet = (layers: number, height: number, seed: number): Furniture => ({
  kind: `boxes ${String(layers)} ${height.toFixed(2)} ${String(seed)}`,
  make: (add) => {
    addPallet(add)
    for (let i = 0; i < layers; i++) {
      for (const [k, x] of [-0.29, 0.29].entries()) {
        for (const [n, z] of [-0.2, 0.2].entries()) {
          const colour = (i * 5 + k * 3 + n * 7 + seed) % 4 === 0 ? 'cream' : 'cardboard'
          add(colour, roundedBox(0.56, height - 0.02, 0.38, 0.015), [
            x,
            0.15 + (i + 0.5) * height,
            z,
          ])
        }
      }
    }
  },
})

/** A checkout where someone sits at a belt. It is along x, and the goods come from the right. */
export const TILL = { length: 3.3, belt: 0.88 }
export const till: Furniture = {
  kind: 'till',
  make: (add) => {
    add('white', roundedBox(TILL.length, 0.78, 0.55, 0.03), [0, 0.42, 0])
    add('dark', box(TILL.length + 0.04, 0.07, 0.6), [0, 0.83, 0])
    add('black', box(1.7, 0.012, 0.42), [0.68, 0.872, 0])
    add('steel', roundedBox(1.1, 0.03, 0.5, 0.01), [-1.05, 0.88, 0])
    add('black', box(0.06, 0.55, 0.06), [-0.32, 1.1, -0.26])
    add('black', roundedBox(0.36, 0.26, 0.03, 0.01), [-0.32, 1.42, -0.26], [0, 0.5, 0])
    add('steel', box(0.02, 1.35, 0.02), [1.5, 1.5, -0.24])
    add('sage', roundedBox(0.3, 0.3, 0.05, 0.02), [1.5, 2.2, -0.24])
    add('dark', roundedBox(0.5, 0.07, 0.48), [-0.35, 0.52, -0.62])
  },
  light: (add) => {
    add('screen', face(0.32, 0.21), [-0.311, 1.42, -0.243], [0, 0.5, 0])
  },
}

const face = (width: number, height: number): BufferGeometry => new PlaneGeometry(width, height)

/** A checkout where people scan their goods themselves, with a small lamp on a pole. */
export const selfCheckout: Furniture = {
  kind: 'self checkout',
  make: (add) => {
    add('white', roundedBox(0.62, 0.9, 0.42, 0.03), [0, 0.45, 0])
    add('steel', box(0.6, 0.03, 0.44), [0, 0.91, 0.02])
    add('black', roundedBox(0.4, 0.32, 0.03, 0.01), [0, 1.36, -0.1], [-0.2, 0, 0])
    add('black', box(0.05, 0.4, 0.05), [0, 1.1, -0.14])
    add('steel', cylinder(0.012, 0.9, 6), [0.26, 1.7, -0.16])
  },
  light: (add) => {
    add('screen', face(0.36, 0.28), [0, 1.363, -0.083], [-0.2, 0, 0])
    add('lamp', sphere(0.035, 8), [0.26, 2.15, -0.16])
  },
}

/** Three steps with pots of flowers. Their blossoms are the same shapes as fruit. */
export const FLOWERS = [0, 1, 2].flatMap((row) =>
  [0, 1, 2, 3].map((column) => ({
    x: -0.63 + column * 0.42,
    y: 0.3 + (2 - row) * 0.2,
    z: -0.55 + row * 0.55,
  })),
)
export const flowerStand: Furniture = {
  kind: 'flower stand',
  make: (add) => {
    for (const { x, y, z } of FLOWERS) {
      add('dark', cylinder(0.13, 0.26, 14, 0.16), [x, y, z])
      add('oak', box(0.42, y - 0.1, 0.54), [x, (y - 0.1) / 2, z])
      for (let i = 0; i < 6; i++) {
        const [angle, out] = [i * 2.4, 0.04 + i * 0.018]
        add(
          'leaf',
          cylinder(0.006, 0.34, 4),
          [x + Math.cos(angle) * out, y + 0.24, z + Math.sin(angle) * out],
          [Math.sin(angle) * 0.25, 0, -Math.cos(angle) * 0.25],
        )
      }
    }
  },
}

/** A shopping trolley, that is pushed along z. */
export const trolley: Furniture = {
  kind: 'trolley',
  make: (add) => {
    for (const side of [-1, 1]) {
      for (let i = 0; i < 4; i++) {
        add('chrome', box(0.01, 0.01, 0.8), [side * (0.22 + i * 0.015), 0.52 + i * 0.12, 0.02])
      }
      for (let i = 0; i < 5; i++) {
        add(
          'chrome',
          box(0.008, 0.38, 0.008),
          [side * 0.245, 0.7, -0.36 + i * 0.19],
          [0, 0, -side * 0.13],
        )
      }
      add('chrome', box(0.02, 0.02, 0.85), [side * 0.2, 0.17, 0])
      add('chrome', box(0.022, 0.78, 0.022), [side * 0.24, 0.5, -0.42], [0.25, 0, 0])
      for (const z of [-0.36, 0.38]) {
        add('tyre', cylinder(0.05, 0.03, 10), [side * 0.2, 0.05, z], [0, 0, Math.PI / 2])
      }
    }
    for (let i = 0; i < 5; i++) {
      add('chrome', box(0.46, 0.008, 0.008), [0, 0.51, -0.36 + i * 0.19])
    }
    for (let i = 0; i < 4; i++) {
      add('chrome', box(0.46 + i * 0.03, 0.008, 0.008), [0, 0.52 + i * 0.12, 0.42])
    }
    add('red', cylinder(0.018, 0.54, 8), [0, 0.96, -0.5], [0, 0, Math.PI / 2])
  },
}

/** A steel rack for boxes, along z. */
export const RACK = { depth: 0.62, height: 2.35, shelves: 4, step: 0.62, lowest: 0.2 }
export const storageRack = (length: number): Furniture => ({
  kind: `storage rack ${length.toFixed(2)}`,
  make: (add) => {
    for (let i = 0; i < RACK.shelves; i++) {
      add('steel', box(RACK.depth, 0.03, length), [0, RACK.lowest + i * RACK.step, 0])
    }
    const bays = Math.max(1, Math.round(length / 2.2))
    for (let i = 0; i <= bays; i++) {
      for (const x of [-0.29, 0.29]) {
        const z = (i / bays - 0.5) * (length - 0.04)
        add('steel', box(0.035, RACK.height, 0.035), [x, RACK.height / 2, z])
      }
    }
  },
})

/** A table where the bakers work. */
export const bakersTable = (width: number): Furniture => ({
  kind: `bakers table ${width.toFixed(2)}`,
  make: (add) => {
    add('oak', roundedBox(width, 0.06, 1.1, 0.02), [0, 0.9, 0])
    add('white', box(width - 0.2, 0.84, 0.9), [0, 0.44, 0])
  },
})

/** A rack on wheels with trays of bread. */
export const TRAYS = { count: 9, step: 0.19, lowest: 0.25 }
export const trayRack: Furniture = {
  kind: 'tray rack',
  make: (add) => {
    for (let i = 0; i < TRAYS.count; i++) {
      add('steel', box(0.62, 0.015, 0.8), [0, TRAYS.lowest + i * TRAYS.step, 0])
    }
    for (const x of [-0.3, 0.3]) {
      for (const z of [-0.38, 0.38]) add('steel', box(0.025, 1.85, 0.025), [x, 0.95, z])
    }
  },
}

/** A machine that kneads dough. */
export const doughMixer: Furniture = {
  kind: 'dough mixer',
  make: (add) => {
    add('casing', roundedBox(0.7, 1.25, 0.5, 0.04), [0, 0.63, -0.25])
    add('casing', roundedBox(0.5, 0.25, 0.6, 0.04), [0, 1.2, 0.15])
    add('steel', cylinder(0.28, 0.4, 24, 0.32), [0, 0.6, 0.3])
    add('steel', cylinder(0.03, 0.4, 10), [0, 0.95, 0.3])
  },
}

/** To move pallets by hand. */
export const palletTruck: Furniture = {
  kind: 'pallet truck',
  make: (add) => {
    for (const x of [-0.18, 0.18]) add('red', roundedBox(0.16, 0.07, 1.15, 0.02), [x, 0.09, 0])
    add('red', roundedBox(0.55, 0.5, 0.22, 0.05), [0, 0.35, -0.68])
    add('black', cylinder(0.02, 0.95, 8), [0, 0.95, -0.95], [-0.5, 0, 0])
    add('black', torus(0.12, 0.018), [0, 1.42, -1.18], [0.6, 0, 0])
    for (const x of [-0.12, 0.12]) {
      add('tyre', cylinder(0.08, 0.06, 14), [x, 0.08, -0.72], [0, 0, Math.PI / 2])
    }
  },
}

/** Lockers for the clothes of so many people. */
export const lockers = (count: number): Furniture => ({
  kind: `lockers ${String(count)}`,
  make: (add) => {
    for (let i = 0; i < count; i++) {
      const x = (i - (count - 1) / 2) * 0.38
      add('navy', roundedBox(0.36, 1.8, 0.45, 0.01), [x, 0.9, 0])
      add('steel', box(0.02, 0.1, 0.02), [x + 0.12, 1, 0.235])
    }
  },
})

/** A row of cupboards with a worktop and a sink. */
export const pantry = (width: number): Furniture => ({
  kind: `pantry ${width.toFixed(2)}`,
  make: (add) => {
    add('white', roundedBox(width, 0.9, 0.6, 0.02), [0, 0.45, 0])
    add('oak', box(width + 0.04, 0.04, 0.64), [0, 0.92, 0])
    add('steel', box(0.5, 0.01, 0.38), [-width / 4, 0.945, 0])
    add('steel', cylinder(0.015, 0.3, 8), [-width / 4, 1.08, -0.2])
    add('black', roundedBox(0.24, 0.34, 0.3, 0.02), [width / 4, 1.11, 0])
  },
})

/** Takes the snow off the shoes of everyone who comes in. */
export const entranceMat = (width: number, depth: number): Furniture => ({
  kind: `entrance mat ${width.toFixed(2)} ${depth.toFixed(2)}`,
  make: (add) => {
    add('black', box(width, 0.012, depth), [0, 0.008, 0])
  },
})

/** A long lamp on a rail, which hangs below the beams of a hall from a roof so many metres above. */
export const railLamp = (length: number, above: number): Furniture => ({
  kind: `rail lamp ${length.toFixed(2)} ${above.toFixed(2)}`,
  isLamp: true,
  make: (add) => {
    add('black', box(length, 0.06, 0.1), [0, -above, 0])
    for (const side of [-0.41, 0.41]) {
      add('black', cylinder(0.006, above, 5), [side * length, -above / 2, 0])
    }
  },
  light: (add) => {
    add('lamp', box(length - 0.3, 0.03, 0.07), [0, -above - 0.045, 0])
  },
})

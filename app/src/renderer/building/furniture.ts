import {
  Box3,
  type BufferGeometry,
  Euler,
  type Group,
  Matrix4,
  Mesh,
  Quaternion,
  SphereGeometry,
  Vector3,
} from 'three/webgpu'
import {
  box,
  cylinder,
  type Parts,
  type Piece,
  Pieces,
  type Point,
  roundedBox,
  sphere,
  torus,
} from '../scene/geometry'
import type { Footprint } from '../people/floor'
import { Goods, type GoodsPiece } from './goods'
import type { MaterialName, Materials } from '../scene/materials'

/** Where a piece of furniture stands. It looks along z, and `turn` turns it in radians. */
export interface Spot {
  at: Point
  turn?: number
  /** How large it is, where 1 is the usual size. */
  size?: number
}

/** A piece of furniture. What gives light can be off, so it is apart from the rest. */
export interface Furniture {
  /** Two with the same kind look the same. */
  kind: string
  make?: (add: Add) => void
  light?: (add: Add) => void
  /** Whether that light is of the lamps of the room. Without it, it is a screen. */
  isLamp?: true
  /** Whether it is so small that nobody misses it from far away, such as a cup. */
  isDetail?: true
}

/** What gives light in one room. */
export interface Lights {
  lamps: Group
  screens: Group
}

/** All furniture of some rooms. However often a piece stands there, it is drawn in one go. */
export class Furnishing {
  /** The packages on the shelves, which are far too many to be furniture. */
  readonly goods = new Goods()
  private readonly solids = new Pieces()
  private readonly details = new Pieces()
  /** What stands in the way of people, by the kind of the piece, around its middle. */
  private readonly extents = new Map<string, readonly Box3[]>()
  private readonly obstacles = new Map<string, Footprint[]>()
  /** By the id of the room. Each room has its own, because its lamps can go out alone. */
  private readonly lights = new Map<string, { lamps: Pieces; screens: Pieces }>()
  private inRoom = { lamps: new Pieces(), screens: new Pieces() }
  private inTheWay: Footprint[] = []
  private floor = 0

  /** What is put after this stands in the room with this id. */
  begin(room: string, floor: number): void {
    this.floor = floor
    this.inTheWay = []
    this.obstacles.set(room, this.inTheWay)
    this.inRoom = { lamps: new Pieces(), screens: new Pieces() }
    this.lights.set(room, this.inRoom)
  }

  put(piece: Furniture, { at, turn, size }: Spot): void {
    const { kind, make, light, isLamp, isDetail } = piece
    if (make) {
      const pieces = isDetail ? this.details : this.solids
      pieces.add(pieceOf(kind, make), at, turn, size)
      this.block(kind, make, { at, turn, size })
    }
    const { lamps, screens } = this.inRoom
    if (light) (isLamp ? lamps : screens).add(pieceOf(kind, light), at, turn, size)
  }

  /** What stands in this room between the ankles and the head of a person, seen from above. */
  footprintsIn(room: string): readonly Footprint[] {
    return this.obstacles.get(room) ?? []
  }

  private block(kind: string, make: (add: Add) => void, { at, turn = 0, size = 1 }: Spot): void {
    const extents = this.extents.get(kind) ?? extentsOf(make)
    this.extents.set(kind, extents)
    const place = new Matrix4()
      .makeRotationY(turn)
      .scale(new Vector3(size, size, size))
      .setPosition(...at)
    for (const extent of extents) {
      const { min, max } = extent.clone().applyMatrix4(place)
      if (max.y < this.floor + ANKLES || min.y > this.floor + HEAD) continue
      this.inTheWay.push({ from: [min.x, min.z], to: [max.x, max.z] })
    }
  }

  build(materials: Materials): {
    furniture: Group
    details: Group
    lights: ReadonlyMap<string, Lights>
    goods: { object: Group; pieces: readonly GoodsPiece[]; all: Group }
  } {
    const lights = [...this.lights].map(([room, { lamps, screens }]): [string, Lights] => [
      room,
      { lamps: lamps.build(materials), screens: screens.build(materials) },
    ])
    const details = this.details.build(materials)
    // It is not worth a shadow, which would come and go with it.
    for (const it of details.children) it.castShadow = false
    return {
      furniture: this.solids.build(materials),
      details,
      lights: new Map(lights),
      goods: this.goods.build(materials),
    }
  }
}

/** People step over what is lower than this, such as a rug, and pass under what hangs higher. */
export const [ANKLES, HEAD] = [0.06, 1.9]

/** The box around each part of a piece. */
function extentsOf(make: (add: Add) => void): Box3[] {
  const extents: Box3[] = []
  make((_, shape, at, rotation = [0, 0, 0]) => {
    const tilt = new Quaternion().setFromEuler(new Euler(...rotation))
    const place = new Matrix4().compose(new Vector3(...at), tilt, ONE)
    extents.push(new Box3().setFromObject(new Mesh(shape.clone().applyMatrix4(place))))
  })
  return extents
}

export const pieceOf = (kind: string, make: (add: Add) => void): Piece => ({
  kind,
  make: (parts) => {
    make(on(parts))
  },
})

/** Gives the same "random" numbers from 0 to 1 every time. */
export function numbers(seed: number): () => number {
  let state = seed
  return () => {
    state = (state * 16807) % 2147483647
    return state / 2147483647
  }
}

export type Add = (
  material: MaterialName,
  shape: BufferGeometry,
  at: Point,
  rotation?: Point,
) => void

const ONE = new Vector3(1, 1, 1)

/** Gives a function that adds the parts of a piece of furniture around its middle. */
function on(parts: Parts): Add {
  return (material, shape, place, rotation = [0, 0, 0]) => {
    const tilt = new Quaternion().setFromEuler(new Euler(...rotation))
    parts.add(
      material,
      shape.clone().applyMatrix4(new Matrix4().compose(new Vector3(...place), tilt, ONE)),
    )
  }
}

export const chair = (colour: MaterialName): Furniture => ({
  kind: `chair ${colour}`,
  make: (add) => {
    add(colour, roundedBox(0.46, 0.07, 0.46, 0.03), [0, 0.46, 0])
    add(colour, roundedBox(0.44, 0.5, 0.05, 0.024), [0, 0.82, -0.23], [-0.12, 0, 0])
    add('steel', cylinder(0.025, 0.36, 8), [0, 0.26, 0])
    for (let i = 0; i < 5; i++) {
      const angle = (i * 2 * Math.PI) / 5
      const foot: Point = [Math.cos(angle) * 0.14, 0.07, Math.sin(angle) * 0.14]
      add('black', box(0.28, 0.025, 0.035), foot, [0, -angle, 0])
    }
  },
})

/** The size of a bench with its chairs, from left to right and from front to back. */
export const BENCH = { width: 3.3, depth: 2.9 }

const BENCH_SEATS = [-0.82, 0.82].flatMap((x) => [-1, 1].map((side) => ({ x, side })))

/** Four desks together, with a screen on each. */
const bench: Furniture = {
  kind: 'bench',
  make: (add) => {
    add('oak', roundedBox(3.3, 0.035, 1.66, 0.012), [0, 0.73, 0])
    for (const x of [-1.5, 0, 1.5]) {
      for (const z of [-0.7, 0.7]) add('white', box(0.05, 0.71, 0.05), [x, 0.355, z])
    }
    add('sage', roundedBox(3.2, 0.38, 0.03, 0.01), [0, 1, 0])
    for (const { x, side } of BENCH_SEATS) {
      add('black', roundedBox(0.62, 0.36, 0.025, 0.008), [x, 1.06, side * 0.24])
      add('steel', cylinder(0.02, 0.2, 8), [x, 0.84, side * 0.22])
      add('steel', cylinder(0.11, 0.012, 20), [x, 0.753, side * 0.22])
      add('white', box(0.4, 0.015, 0.13), [x, 0.755, side * 0.55])
    }
  },
  light: (add) => {
    for (const { x, side } of BENCH_SEATS) {
      add('screen', box(0.59, 0.33, 0.002), [x, 1.06, side * 0.2545])
    }
  },
}

export const cup = (colour: MaterialName): Furniture => ({
  kind: `cup ${colour}`,
  isDetail: true,
  make: (add) => {
    add(colour, cylinder(0.035, 0.09, 12), [0, 0.045, 0])
  },
})

const paper: Furniture = {
  kind: 'paper',
  isDetail: true,
  make: (add) => {
    add('paper', box(0.21, 0.02, 0.29), [0, 0.01, 0])
  },
}

/** Four desks together, with a chair and some things on each. Gives the four chairs. */
export function putBench(to: Furnishing, at: Point, random: () => number): Required<Spot>[] {
  to.put(bench, { at })
  return BENCH_SEATS.map(({ x, side }) => {
    const place = (dx: number, y: number, z: number): Point => [
      at[0] + x + dx,
      at[1] + y,
      at[2] + side * z,
    ]
    if (random() > 0.4) {
      to.put(cup(random() > 0.5 ? 'white' : 'rust'), { at: place(0.42, 0.745, 0.5) })
    }
    if (random() > 0.5) {
      to.put(paper, { at: place(-0.42, 0.747, 0.5), turn: random() * 0.6 - 0.3 })
    }
    const turn = side > 0 ? Math.PI : 0
    to.put(chair(random() > 0.5 ? 'dark' : 'felt'), { at: place(0, 0, 1.15), turn })
    return { at: place(0, 0, 1.13), turn, size: 1 }
  })
}

/** A table to meet at, along x. */
export const table = (width: number, depth: number): Furniture => ({
  kind: `table ${width.toFixed(2)} ${depth.toFixed(2)}`,
  make: (add) => {
    add('oak', roundedBox(width, 0.045, depth, 0.02), [0, 0.74, 0])
    for (const side of [-1, 1]) {
      add('black', box(0.08, 0.7, depth * 0.5), [side * width * 0.33, 0.36, 0])
    }
  },
})

export const laptop: Furniture = {
  kind: 'laptop',
  isDetail: true,
  make: (add) => {
    add('aluminium', roundedBox(0.3, 0.018, 0.22, 0.005), [0, 0.775, 0])
  },
}

/** A large screen on a stand. */
export const bigScreen = (width: number, height: number): Furniture => ({
  kind: `big screen ${width.toFixed(2)} ${height.toFixed(2)}`,
  make: (add) => {
    add('black', roundedBox(width, height, 0.05, 0.012), [0, 1.55, 0.03])
    for (const side of [-0.3, 0.3]) {
      add('frame', box(0.05, 1.6, 0.04), [side * width, 0.8, -0.02])
      add('frame', box(0.05, 0.04, 0.6), [side * width, 0.02, 0])
    }
  },
  light: (add) => {
    add('screen', box(width - 0.08, height - 0.08, 0.002), [0, 1.55, 0.0565])
  },
})

export const roundTable = (radius: number): Furniture => ({
  kind: `round table ${radius.toFixed(2)}`,
  make: (add) => {
    add('white', cylinder(radius, 0.03, 36), [0, 0.73, 0])
    add('black', cylinder(0.03, 0.72, 10), [0, 0.36, 0])
    add('black', cylinder(0.24, 0.02, 24), [0, 0.01, 0])
  },
})

export const sofa = (colour: MaterialName, width: number): Furniture => ({
  kind: `sofa ${colour} ${width.toFixed(2)}`,
  make: (add) => {
    add(colour, roundedBox(width, 0.32, 0.85, 0.07), [0, 0.28, 0])
    add(colour, roundedBox(width, 0.5, 0.2, 0.08), [0, 0.62, -0.34])
    for (const side of [-1, 1]) {
      add(colour, roundedBox(0.17, 0.42, 0.85, 0.07), [(side * width) / 2, 0.42, 0])
      for (const z of [-0.3, 0.3]) {
        add('black', cylinder(0.02, 0.13, 8), [side * (width / 2 - 0.12), 0.065, z])
      }
    }
  },
})

export const rug = (colour: MaterialName, width: number, depth: number): Furniture => ({
  kind: `rug ${colour} ${width.toFixed(2)} ${depth.toFixed(2)}`,
  make: (add) => {
    add(colour, roundedBox(width, 0.02, depth, 0.008), [0, 0.01, 0])
  },
})

const BOOKS = ['navy', 'rust', 'cream', 'sage', 'ochre', 'white'] as const

/** Shelves with books. Another `seed` gives other books. */
export const bookshelf = (width: number, height: number, seed = 1): Furniture => ({
  kind: `bookshelf ${width.toFixed(2)} ${height.toFixed(2)} ${String(seed)}`,
  make: (add) => {
    const random = numbers(seed * 7919)
    const step = (height - 0.1) / 4
    for (let i = 0; i < 5; i++) add('oak', box(width, 0.03, 0.34), [0, 0.1 + i * step, 0])
    for (const side of [-1, 1]) {
      add('oak', box(0.03, height, 0.34), [(side * width) / 2, height / 2, 0])
    }
    for (let i = 0; i < 4; i++) {
      for (let x = -width / 2 + 0.08; x < width / 2 - 0.12;) {
        const [w, h] = [0.03 + random() * 0.04, Math.min(step - 0.06, 0.2 + random() * 0.12)]
        const colour = BOOKS[Math.floor(random() * BOOKS.length)] ?? 'white'
        if (random() > 0.25) add(colour, box(w, h, 0.22), [x + w / 2, 0.115 + i * step + h / 2, 0])
        x += w + 0.008
      }
    }
  },
})

const PLANTS = 3

/** A plant in a pot, about 1.6 metres high. There are a few that differ, chosen by `index`. */
export const plant = (index: number): Furniture => {
  const kind = index % PLANTS
  return {
    kind: `plant ${String(kind)}`,
    make: (add) => {
      const random = numbers(kind * 31 + 7)
      add(kind === 1 ? 'rust' : 'white', cylinder(0.2, 0.42, 28, 0.24), [0, 0.21, 0])
      add('dark', cylinder(0.02, 0.9, 6), [0, 0.8, 0])
      const leaf = sphere(1, 10).scale(0.13, 0.34, 0.03)
      for (let i = 0; i < 26; i++) {
        const lean = 0.5 + random() * 0.7
        const outwards = leaf
          .clone()
          .translate(0, 0.28, 0)
          .rotateX(lean)
          .rotateY(i * 2.4)
        add('leaf', outwards, [0, 0.45 + i * 0.035, 0])
      }
    },
  }
}

/** A lamp shade that hangs from a ceiling at the height of the spot. */
export const pendant = (cord: number): Furniture => ({
  kind: `pendant ${cord.toFixed(2)}`,
  isLamp: true,
  make: (add) => {
    add('black', cylinder(0.008, cord, 6), [0, -cord / 2, 0])
  },
  light: (add) => {
    const shade = new SphereGeometry(0.24, 24, 12, 0, Math.PI * 2, 0, Math.PI / 2)
    add('pendant', shade, [0, -cord - 0.24, 0])
  },
})

/** A long lamp that hangs from a ceiling at the height of the spot. It shines down and up. */
export const lamp = (length: number): Furniture => ({
  kind: `lamp ${length.toFixed(2)}`,
  isLamp: true,
  make: (add) => {
    add('black', box(length + 0.04, 0.05, 0.1), [0, -0.42, 0])
    for (const side of [-0.42, 0.42]) {
      add('black', cylinder(0.006, 0.4, 6), [side * length, -0.2, 0])
    }
  },
  light: (add) => {
    add('lamp', box(length, 0.035, 0.075), [0, -0.455, 0])
    add('lamp', box(length, 0.012, 0.06), [0, -0.391, 0])
  },
})

/** A closed cabinet for servers, with their small lights in front. */
export const serverRack: Furniture = {
  kind: 'server rack',
  make: (add) => {
    add('black', box(0.6, 2, 1), [0, 1.03, 0])
    add('dark', box(0.54, 1.9, 0.02), [0, 1.03, 0.505])
    for (let i = 0; i < 12; i++) {
      add('frame', box(0.48, 0.09, 0.012), [0, 0.24 + i * 0.145, 0.518])
    }
  },
  light: (add) => {
    for (let i = 0; i < 12; i++) {
      add('screen', box(0.012, 0.012, 0.004), [-0.2, 0.24 + i * 0.145, 0.526])
      if (i % 3 !== 0) add('lamp', box(0.012, 0.012, 0.004), [-0.17, 0.24 + i * 0.145, 0.526])
    }
  },
}

/** Steel shelves with boxes of spare parts. */
export const partsShelf: Furniture = {
  kind: 'parts shelf',
  make: (add) => {
    const random = numbers(11)
    const [width, height, depth] = [1.6, 1.9, 0.45]
    for (const x of [-1, 1]) {
      for (const z of [-1, 1]) {
        const post: Point = [(x * width) / 2, height / 2, (z * (depth - 0.04)) / 2]
        add('galvanised', box(0.035, height, 0.035), post)
      }
    }
    for (let i = 0; i < 4; i++) {
      const y = 0.15 + i * 0.55
      add('galvanised', box(width, 0.025, depth), [0, y, 0])
      if (i === 3) continue
      for (let x = -width / 2 + 0.08; x < width / 2 - 0.3;) {
        const [w, h] = [0.24 + random() * 0.18, 0.16 + random() * 0.2]
        const colour = (['blue', 'paper', 'red', 'cream'] as const)[Math.floor(random() * 4)]
        if (random() > 0.2)
          add(colour ?? 'paper', box(w, h, 0.36), [x + w / 2, y + 0.013 + h / 2, 0])
        x += w + 0.05
      }
    }
  },
}

/** Steel shelves with plain packages in these colours. Another `seed` gives other packages. */
export const coldShelf = (
  width: number,
  goods: readonly MaterialName[],
  seed: number,
): Furniture => ({
  kind: `cold shelf ${width.toFixed(2)} ${goods.join(' ')} ${String(seed)}`,
  make: (add) => {
    const random = numbers(seed * 7919)
    const [height, depth, step] = [2.2, 0.6, 0.6]
    for (const x of [-1, 1]) {
      for (const z of [-0.27, 0.27]) {
        add('frame', box(0.035, height, 0.035), [x * (width / 2 - 0.02), height / 2, z])
      }
    }
    for (let i = 0; i < 4; i++) {
      const y = 0.25 + i * step
      add('frame', box(width, 0.03, depth), [0, y, 0])
      for (let x = -width / 2 + 0.1; x < width / 2 - 0.3;) {
        const [w, h] = [0.22 + random() * 0.2, 0.16 + random() * 0.22]
        const colour = goods[Math.floor(random() * goods.length)] ?? 'white'
        const at: Point = [x + w / 2, y + 0.016 + h / 2, 0]
        if (random() > 0.2) add(colour, roundedBox(w, h, 0.42, 0.015), at)
        x += w + 0.04
      }
    }
  },
})

/** A bench to work at, with a vice and a board for tools behind it. */
export const workbench: Furniture = {
  kind: 'workbench',
  make: (add) => {
    add('oak', box(1.6, 0.05, 0.7), [0, 0.9, 0])
    for (const x of [-0.74, 0.74]) add('frame', box(0.06, 0.88, 0.6), [x, 0.44, 0])
    add('frame', box(1.5, 0.03, 0.5), [0, 0.2, 0])
    add('steel', box(1.5, 0.75, 0.02), [0, 1.55, -0.33])
    add('blue', box(0.14, 0.14, 0.22), [0.5, 1, 0.2])
    add('red', box(0.42, 0.2, 0.22), [-0.4, 1.025, 0])
  },
}

export const fireExtinguisher: Furniture = {
  kind: 'fire extinguisher',
  make: (add) => {
    add('red', cylinder(0.08, 0.45, 20), [0, 0.95, 0.1])
    add('black', cylinder(0.025, 0.12, 10), [0, 1.23, 0.1])
    add('white', box(0.22, 0.3, 0.006), [0, 1.75, 0.005])
  },
}

/** A screen on a wall behind it. */
export const wallScreen = (width: number, height: number): Furniture => ({
  kind: `wall screen ${width.toFixed(2)} ${height.toFixed(2)}`,
  make: (add) => {
    add('black', roundedBox(width, height, 0.05, 0.012), [0, 1.55, 0.03])
  },
  light: (add) => {
    add('screen', box(width - 0.08, height - 0.08, 0.002), [0, 1.55, 0.0565])
  },
})

/** Where guests are received. Whoever works there stands behind it, with a screen of their own. */
export const receptionDesk = (width: number): Furniture => ({
  kind: `reception desk ${width.toFixed(2)}`,
  make: (add) => {
    add('plank', roundedBox(width, 1.05, 0.7, 0.03), [0, 0.53, 0])
    add('white', roundedBox(width + 0.2, 0.05, 0.86, 0.02), [0, 1.08, 0])
    add('black', roundedBox(0.5, 0.32, 0.02, 0.005), [-0.7, 1.3, -0.1])
    add('steel', cylinder(0.02, 0.08, 8), [-0.7, 1.13, -0.09])
  },
  light: (add) => {
    add('screen', box(0.46, 0.28, 0.002), [-0.7, 1.3, -0.1115])
  },
})

export const plate: Furniture = {
  kind: 'plate',
  isDetail: true,
  make: (add) => {
    add('white', cylinder(0.12, 0.015, 20), [0, 0.008, 0])
    add('green', sphere(0.045, 8).scale(1, 0.5, 1), [0.03, 0.02, 0])
    add('ochre', sphere(0.05, 8).scale(1, 0.5, 1), [-0.035, 0.02, 0.02])
  },
}

/** A counter where guests take their food, with warm lamps over it. */
export const buffet = (width: number): Furniture => ({
  kind: `buffet ${width.toFixed(2)}`,
  make: (add) => {
    add('plank', roundedBox(width, 0.86, 0.75, 0.02), [0, 0.43, 0])
    add('steel', roundedBox(width + 0.06, 0.04, 0.8, 0.01), [0, 0.88, 0])
    // Along it, guests slide their trays.
    for (const z of [0.46, 0.54]) add('steel', box(width, 0.02, 0.03), [0, 0.84, z])
    const pans = Math.max(1, Math.floor((width - 0.2) / 0.5))
    const food = ['green', 'ochre', 'red', 'cream', 'rust'] as const
    for (let i = 0; i < pans; i++) {
      const x = ((i + 0.5) / pans - 0.5) * (width - 0.2)
      add('aluminium', roundedBox(0.42, 0.05, 0.5, 0.01), [x, 0.91, 0])
      add(food[i % food.length] ?? 'green', roundedBox(0.36, 0.03, 0.44, 0.012), [x, 0.93, 0])
    }
    for (const side of [-1, 1]) {
      add('frame', box(0.03, 0.62, 0.03), [side * (width / 2 - 0.05), 1.2, -0.3])
    }
    add('frame', box(width, 0.05, 0.3), [0, 1.52, -0.2])
  },
  light: (add) => {
    add('pendant', box(width - 0.2, 0.015, 0.06), [0, 1.49, -0.15])
  },
})

const RINGS = [0, 1, 2, 3].map((i) => ({ x: i % 2 === 0 ? -0.22 : 0.22, z: i > 1 ? 0.22 : -0.22 }))

/** A worktop to stand around, along z, with a stove at its middle and a sink at the back. */
export const kitchenIsland = (length: number): Furniture => ({
  kind: `kitchen island ${length.toFixed(2)}`,
  make: (add) => {
    add('steel', roundedBox(1, 0.9, length, 0.02), [0, 0.45, 0])
    add('aluminium', roundedBox(1.1, 0.03, length + 0.1, 0.01), [0, 0.92, 0])
    for (const { x, z } of RINGS) add('black', cylinder(0.13, 0.006, 24), [x, 0.938, z])
    if (length < 2) return
    const sink = -length / 2 + 0.5
    add('dark', box(0.5, 0.006, 0.4), [0, 0.937, sink])
    add('aluminium', cylinder(0.015, 0.35, 8), [-0.32, 1.1, sink])
    add('aluminium', box(0.2, 0.025, 0.025), [-0.23, 1.27, sink])
  },
  light: (add) => {
    // Two pots stand on the others.
    for (const { x, z } of RINGS.slice(1, 3)) {
      add('hob', torus(0.105, 0.012).rotateX(Math.PI / 2), [x, 0.941, z])
    }
  },
})

/** What stands on such a worktop. */
export const pots: Furniture = {
  kind: 'pots',
  isDetail: true,
  make: (add) => {
    add('steel', cylinder(0.12, 0.2, 24), [-0.22, 1.04, -0.22])
    add('copper', cylinder(0.11, 0.14, 24), [0.22, 1.01, 0.22])
    add('black', box(0.2, 0.02, 0.03), [0.42, 1.05, 0.22])
  },
}

export const plates: Furniture = {
  kind: 'plates',
  isDetail: true,
  make: (add) => {
    for (let i = 0; i < 6; i++) add('white', cylinder(0.11, 0.012, 20), [0, 0.006 + i * 0.016, 0])
  },
}

/** Hangs over a stove, along z, from a ceiling so many metres above it. */
export const kitchenHood = (length: number, above: number): Furniture => ({
  kind: `kitchen hood ${length.toFixed(2)} ${above.toFixed(2)}`,
  make: (add) => {
    add('steel', roundedBox(0.9, 0.4, length, 0.04), [0, -above + 0.2, 0])
    for (const side of [-1, 1]) {
      add('steel', cylinder(0.008, above - 0.4, 6), [0, -(above - 0.4) / 2, side * length * 0.4])
    }
  },
  light: (add) => {
    for (const z of [-0.3, 0.3]) add('lamp', box(0.4, 0.012, 0.08), [0, -above - 0.004, z * length])
  },
})

export const fridge: Furniture = {
  kind: 'fridge',
  make: (add) => {
    add('steel', roundedBox(0.8, 1.95, 0.75, 0.02), [0, 0.98, 0])
    add('dark', box(0.006, 1.8, 0.01), [0, 1, 0.378])
    for (const side of [-1, 1]) add('frame', box(0.02, 0.4, 0.03), [side * 0.06, 1.1, 0.39])
  },
  light: (add) => {
    add('screen', box(0.1, 0.035, 0.004), [0.2, 1.82, 0.378])
  },
}

/** Two ovens under a worktop, and one at the height of the eyes. */
export const ovens: Furniture = {
  kind: 'ovens',
  make: (add) => {
    add('steel', roundedBox(1.8, 0.9, 0.7, 0.02), [0, 0.45, 0])
    add('steel', roundedBox(0.8, 0.7, 0.62, 0.02), [-0.45, 1.27, -0.03])
    for (const x of [-0.45, 0.45]) {
      add('black', box(0.6, 0.42, 0.01), [x, 0.45, 0.352])
      add('aluminium', box(0.6, 0.025, 0.03), [x, 0.72, 0.37])
    }
    add('black', box(0.6, 0.42, 0.01), [-0.45, 1.25, 0.285])
  },
  light: (add) => {
    add('pendant', box(0.5, 0.05, 0.004), [-0.45, 0.6, 0.36])
    add('pendant', box(0.5, 0.05, 0.004), [-0.45, 1.41, 0.293])
    add('screen', box(0.16, 0.04, 0.004), [-0.45, 1.54, 0.283])
  },
}

/** A low cupboard with coffee on it. */
export const sideboard = (width: number): Furniture => ({
  kind: `sideboard ${width.toFixed(2)}`,
  make: (add) => {
    add('plank', roundedBox(width, 0.8, 0.42, 0.015), [0, 0.46, 0])
    add('black', box(width - 0.1, 0.06, 0.36), [0, 0.03, 0])
    add('black', roundedBox(0.24, 0.34, 0.3, 0.02), [-width / 2 + 0.3, 1.03, 0])
    for (let i = 0; i < 3; i++) {
      add('white', cylinder(0.035, 0.08, 12), [width / 2 - 0.2 - i * 0.12, 0.9, 0.03])
    }
  },
  light: (add) => {
    add('screen', box(0.08, 0.04, 0.004), [-width / 2 + 0.3, 1.12, 0.152])
  },
})

/** A wide board to pin drawings on. It stands by itself. */
export const pinboard = (width: number): Furniture => ({
  kind: `pinboard ${width.toFixed(2)}`,
  make: (add) => {
    const random = numbers(23)
    add('felt', roundedBox(width, 1.25, 0.04, 0.01), [0, 1.3, 0])
    for (const side of [-1, 1]) {
      add('black', box(0.04, 1.9, 0.04), [side * (width / 2 + 0.02), 0.95, 0])
      add('black', box(0.05, 0.04, 0.6), [side * (width / 2 + 0.02), 0.02, 0])
    }
    const sheets = Math.floor((width - 0.2) / 0.42)
    const colours = ['paper', 'white', 'ochre', 'sage', 'paper'] as const
    for (let i = 0; i < sheets * 2; i++) {
      const x = -width / 2 + 0.3 + (i % sheets) * 0.42
      const y = 1.02 + Math.floor(i / sheets) * 0.52 + random() * 0.08
      const colour = colours[Math.floor(random() * colours.length)] ?? 'paper'
      add(colour, box(0.24 + random() * 0.1, 0.3 + random() * 0.1, 0.004), [x, y, 0.023])
    }
  },
})

/** A high table to stand at, with a model of a building and samples on it. */
export const modelTable: Furniture = {
  kind: 'model table',
  make: (add) => {
    add('oak', roundedBox(1.7, 0.05, 0.85, 0.015), [0, 0.98, 0])
    for (const x of [-0.75, 0.75]) {
      for (const z of [-0.34, 0.34]) add('black', box(0.05, 0.96, 0.05), [x, 0.48, z])
    }
    add('paper', box(0.9, 0.02, 0.6), [-0.25, 1.015, 0])
    add('white', box(0.42, 0.1, 0.2), [-0.3, 1.075, 0.04])
    add('white', box(0.16, 0.2, 0.16), [-0.05, 1.125, -0.1])
    add('ochre', box(0.12, 0.02, 0.12), [0.5, 1.015, 0.15])
    add('sage', box(0.12, 0.02, 0.12), [0.65, 1.015, 0.15])
    add('rust', box(0.12, 0.02, 0.12), [0.5, 1.015, -0.02])
  },
}

/** To reach the pipes under a ceiling. */
export const stepladder: Furniture = {
  kind: 'stepladder',
  make: (add) => {
    for (const side of [-1, 1]) {
      add('aluminium', box(0.05, 1.72, 0.03), [side * 0.24, 0.84, 0.17], [-0.2, 0, 0])
      add('aluminium', box(0.04, 1.7, 0.025), [side * 0.22, 0.83, -0.2], [0.2, 0, 0])
    }
    for (let i = 0; i < 5; i++) {
      add('aluminium', box(0.46, 0.025, 0.09), [0, 0.3 + i * 0.3, 0.28 - i * 0.06])
    }
    add('red', box(0.5, 0.04, 0.16), [0, 1.68, 0])
  },
}

export const toolbox: Furniture = {
  kind: 'toolbox',
  make: (add) => {
    add('red', roundedBox(0.5, 0.22, 0.26, 0.02), [0, 0.12, 0])
    add('black', box(0.3, 0.03, 0.03), [0, 0.28, 0])
    for (const x of [-0.14, 0.14]) add('black', box(0.02, 0.07, 0.03), [x, 0.25, 0])
  },
}

/** The same piece so many metres higher, for example on a table. */
export const lifted = ({ kind, make, ...others }: Furniture, height: number): Furniture => ({
  ...others,
  kind: `${kind} at ${height.toFixed(3)}`,
  ...(make && {
    make: (add) => {
      make((material, shape, [x, y, z], rotation) => {
        add(material, shape, [x, y + height, z], rotation)
      })
    },
  }),
})

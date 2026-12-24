import {
  type BufferGeometry,
  Euler,
  Matrix4,
  Quaternion,
  SphereGeometry,
  Vector3,
} from 'three/webgpu'
import { box, cylinder, type Parts, type Point, roundedBox, sphere } from '../scene/geometry'
import type { MaterialName } from '../scene/materials'

/** Where a piece of furniture stands. It looks along z, and `turn` turns it in radians. */
export interface Spot {
  at: Point
  turn?: number
}

/** Gives the same "random" numbers from 0 to 1 every time. */
export function numbers(seed: number): () => number {
  let state = seed
  return () => {
    state = (state * 16807) % 2147483647
    return state / 2147483647
  }
}

type Add = (material: MaterialName, shape: BufferGeometry, at: Point, rotation?: Point) => void

const ONE = new Vector3(1, 1, 1)

/** Gives a function that adds parts to a piece of furniture, as if it stood in the middle. */
export function on(parts: Parts, { at, turn = 0 }: Spot): Add {
  return (material, shape, place, rotation = [0, 0, 0]) => {
    const tilt = new Quaternion().setFromEuler(new Euler(...rotation))
    const inPlace = new Matrix4().compose(new Vector3(...place), tilt, ONE)
    parts.add(material, shape.clone().applyMatrix4(inPlace), at, [0, turn, 0])
  }
}

export function addChair(parts: Parts, spot: Spot, colour: MaterialName): void {
  const add = on(parts, spot)
  add(colour, roundedBox(0.46, 0.07, 0.46, 0.03), [0, 0.46, 0])
  add(colour, roundedBox(0.44, 0.5, 0.05, 0.024), [0, 0.82, -0.23], [-0.12, 0, 0])
  add('steel', cylinder(0.025, 0.36, 8), [0, 0.26, 0])
  for (let i = 0; i < 5; i++) {
    const angle = (i * 2 * Math.PI) / 5
    const foot: Point = [Math.cos(angle) * 0.14, 0.07, Math.sin(angle) * 0.14]
    add('black', box(0.28, 0.025, 0.035), foot, [0, -angle, 0])
  }
}

/** The size of a bench with its chairs, from left to right and from front to back. */
export const BENCH = { width: 3.3, depth: 2.9 }

/**
 * Four desks together, with a screen, a chair and some things on each. Gives the four chairs. The
 * pictures on the screens go in `lights`, because they can be off.
 */
export function addBench(
  parts: Parts,
  lights: Parts,
  { at }: Spot,
  random: () => number,
): Required<Spot>[] {
  const add = on(parts, { at })
  const light = on(lights, { at })
  add('oak', roundedBox(3.3, 0.035, 1.66, 0.012), [0, 0.73, 0])
  for (const x of [-1.5, 0, 1.5]) {
    for (const z of [-0.7, 0.7]) add('white', box(0.05, 0.71, 0.05), [x, 0.355, z])
  }
  add('sage', roundedBox(3.2, 0.38, 0.03, 0.01), [0, 1, 0])
  return [-0.82, 0.82].flatMap((x) =>
    [-1, 1].map((side) => {
      add('black', roundedBox(0.62, 0.36, 0.025, 0.008), [x, 1.06, side * 0.24])
      light('screen', box(0.59, 0.33, 0.002), [x, 1.06, side * 0.2545])
      add('steel', cylinder(0.02, 0.2, 8), [x, 0.84, side * 0.22])
      add('steel', cylinder(0.11, 0.012, 20), [x, 0.753, side * 0.22])
      add('white', box(0.4, 0.015, 0.13), [x, 0.755, side * 0.55])
      if (random() > 0.4) {
        const cup = random() > 0.5 ? 'white' : 'rust'
        add(cup, cylinder(0.035, 0.09, 12), [x + 0.42, 0.79, side * 0.5])
      }
      if (random() > 0.5) {
        const paper: Point = [x - 0.42, 0.757, side * 0.5]
        add('paper', box(0.21, 0.02, 0.29), paper, [0, random() * 0.6 - 0.3, 0])
      }
      const turn = side > 0 ? Math.PI : 0
      const place = (out: number): Point => [at[0] + x, at[1], at[2] + side * out]
      addChair(parts, { at: place(1.15), turn }, random() > 0.5 ? 'dark' : 'felt')
      return { at: place(1.13), turn }
    }),
  )
}

export function addRoundTable(parts: Parts, spot: Spot, radius: number): void {
  const add = on(parts, spot)
  add('white', cylinder(radius, 0.03, 36), [0, 0.73, 0])
  add('black', cylinder(0.03, 0.72, 10), [0, 0.36, 0])
  add('black', cylinder(0.24, 0.02, 24), [0, 0.01, 0])
}

export function addSofa(parts: Parts, spot: Spot, colour: MaterialName, width: number): void {
  const add = on(parts, spot)
  add(colour, roundedBox(width, 0.32, 0.85, 0.07), [0, 0.28, 0])
  add(colour, roundedBox(width, 0.5, 0.2, 0.08), [0, 0.62, -0.34])
  for (const side of [-1, 1]) {
    add(colour, roundedBox(0.17, 0.42, 0.85, 0.07), [(side * width) / 2, 0.42, 0])
    for (const z of [-0.3, 0.3]) {
      add('black', cylinder(0.02, 0.13, 8), [side * (width / 2 - 0.12), 0.065, z])
    }
  }
}

export function addRug(
  parts: Parts,
  { at }: Spot,
  colour: MaterialName,
  width: number,
  depth: number,
): void {
  on(parts, { at })(colour, roundedBox(width, 0.02, depth, 0.008), [0, 0.01, 0])
}

const BOOKS = ['navy', 'rust', 'cream', 'sage', 'ochre', 'white'] as const

export function addShelf(
  parts: Parts,
  spot: Spot,
  width: number,
  height: number,
  random: () => number,
): void {
  const add = on(parts, spot)
  const step = (height - 0.1) / 4
  for (let i = 0; i < 5; i++) add('oak', box(width, 0.03, 0.34), [0, 0.1 + i * step, 0])
  for (const side of [-1, 1]) {
    add('oak', box(0.03, height, 0.34), [(side * width) / 2, height / 2, 0])
  }
  for (let i = 0; i < 4; i++) {
    for (let x = -width / 2 + 0.08; x < width / 2 - 0.12;) {
      const [w, h] = [0.03 + random() * 0.04, 0.2 + random() * 0.12]
      const colour = BOOKS[Math.floor(random() * BOOKS.length)] ?? 'white'
      if (random() > 0.25) add(colour, box(w, h, 0.22), [x + w / 2, 0.115 + i * step + h / 2, 0])
      x += w + 0.008
    }
  }
}

/** A plant in a pot, about 1.6 metres high at `size` 1. */
export function addPlant(parts: Parts, spot: Spot, size: number, random: () => number): void {
  const add = on(parts, spot)
  const pot = random() > 0.5 ? 'white' : 'rust'
  add(pot, cylinder(0.2 * size, 0.42 * size, 28, 0.24 * size), [0, 0.21 * size, 0])
  add('dark', cylinder(0.02, 0.9 * size, 6), [0, 0.8 * size, 0])
  const leaf = sphere(1, 10).scale(0.13 * size, 0.34 * size, 0.03 * size)
  for (let i = 0; i < 26; i++) {
    const turn = i * 2.4
    const lean = 0.5 + random() * 0.7
    const outwards = leaf
      .clone()
      .translate(0, 0.28 * size, 0)
      .rotateX(lean)
      .rotateY(turn)
    add('leaf', outwards, [0, (0.45 + i * 0.035) * size, 0])
  }
}

/** A lamp shade that hangs from a ceiling at the height of the spot. The light goes in `lights`. */
export function addPendant(parts: Parts, lights: Parts, spot: Spot, cord: number): void {
  on(parts, spot)('black', cylinder(0.008, cord, 6), [0, -cord / 2, 0])
  const shade = new SphereGeometry(0.24, 24, 12, 0, Math.PI * 2, 0, Math.PI / 2)
  on(lights, spot)('pendant', shade, [0, -cord - 0.24, 0])
}

/** A long lamp that hangs from a ceiling at the height of the spot. */
export function addLamp(parts: Parts, lights: Parts, spot: Spot, length: number): void {
  const add = on(parts, spot)
  add('black', box(length + 0.04, 0.05, 0.1), [0, -0.42, 0])
  on(lights, spot)('lamp', box(length, 0.035, 0.075), [0, -0.455, 0])
  for (const side of [-0.42, 0.42]) {
    add('black', cylinder(0.006, 0.4, 6), [side * length, -0.2, 0])
  }
}

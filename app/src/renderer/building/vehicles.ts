import { type BufferGeometry, ExtrudeGeometry, PlaneGeometry, Shape } from 'three/webgpu'
import { box, cylinder, roundedBox, torus } from '../scene/geometry'
import type { MaterialName } from '../scene/materials'
import type { Add, Furniture } from './furniture'

/** A corner of a side view. With four numbers, the line to it is a curve that leans to the first two. */
type Corner = readonly [number, number] | readonly [number, number, number, number]

/** A side view along x, pulled out to a width along z, with round edges. */
function pulledOut(corners: readonly Corner[], width: number, round: number): BufferGeometry {
  const side = new Shape()
  corners.forEach((corner, i) => {
    if (corner.length === 4) side.quadraticCurveTo(...corner)
    else if (i === 0) side.moveTo(...corner)
    else side.lineTo(...corner)
  })
  side.closePath()
  return new ExtrudeGeometry(side, {
    depth: width - 2 * round,
    bevelEnabled: true,
    bevelThickness: round,
    bevelSize: round * 0.7,
    bevelSegments: 2,
    curveSegments: 6,
    steps: 1,
  }).translate(0, 0, -width / 2 + round)
}

/** Two kinds of cars of no brand: one with a high back, and a lower one. From the 3D design. */
const CARS: readonly Readonly<Record<'body' | 'roof' | 'glass', () => BufferGeometry>>[] = [
  {
    body: () =>
      pulledOut(
        [
          [-2.1, 0.32],
          [-2.16, 0.62],
          [-2.12, 0.9, -1.75, 0.94],
          [-0.95, 1],
          [1.95, 1.02],
          [2.14, 0.98, 2.14, 0.72],
          [2.1, 0.32],
        ],
        1.76,
        0.1,
      ),
    roof: () =>
      pulledOut(
        [
          [-1.05, 0.97],
          [-0.45, 1.44, -0.1, 1.49],
          [1.2, 1.5],
          [1.75, 1.46, 1.95, 1],
        ],
        1.56,
        0.16,
      ),
    glass: () =>
      pulledOut(
        [
          [-1, 1],
          [-0.44, 1.4, -0.15, 1.42],
          [1.2, 1.43],
          [1.65, 1.4, 1.86, 1.02],
        ],
        1.64,
        0.13,
      ),
  },
  {
    body: () =>
      pulledOut(
        [
          [-2.2, 0.3],
          [-2.24, 0.6],
          [-2.2, 0.82, -1.8, 0.86],
          [-0.9, 0.93],
          [1.5, 0.95],
          [2.2, 0.93, 2.24, 0.7],
          [2.18, 0.3],
        ],
        1.78,
        0.1,
      ),
    roof: () =>
      pulledOut(
        [
          [-1.05, 0.9],
          [-0.4, 1.36, 0, 1.4],
          [0.7, 1.4],
          [1.2, 1.36, 1.85, 0.93],
        ],
        1.54,
        0.16,
      ),
    glass: () =>
      pulledOut(
        [
          [-1, 0.94],
          [-0.38, 1.3, 0, 1.33],
          [0.7, 1.33],
          [1.15, 1.3, 1.7, 0.96],
        ],
        1.62,
        0.13,
      ),
  },
]

export const CAR_PAINTS = ['redPaint', 'silverPaint', 'bluePaint', 'darkPaint'] as const

const LYING = Math.PI / 2

function addWheel(
  add: Add,
  [x, z]: readonly [number, number],
  radius: number,
  width: number,
): void {
  add('tyre', cylinder(radius, width, 24), [x, radius, z], [LYING, 0, 0])
  add('aluminium', cylinder(radius * 0.63, width + 0.01, 16), [x, radius, z], [LYING, 0, 0])
}

/** A car along x, that looks to the left. */
export const car = (kind: number, paint: MaterialName): Furniture => {
  const index = kind % CARS.length
  return {
    kind: `car ${String(index)} ${paint}`,
    make: (add) => {
      const shapes = CARS[index]
      if (!shapes) return
      add(paint, shapes.body(), [0, 0, 0])
      add(paint, shapes.roof(), [0, 0, 0])
      add('carGlass', shapes.glass(), [0, 0, 0])
      add('black', box(3.9, 0.12, 1.6), [0, 0.3, 0])
      for (const x of [-1.32, 1.34]) {
        for (const side of [-1, 1]) {
          addWheel(add, [x, side * 0.8], 0.33, 0.24)
          add('black', torus(0.38, 0.03), [x, 0.34, side * 0.86])
        }
      }
      for (const side of [-1, 1]) {
        add('chrome', roundedBox(0.1, 0.13, 0.36, 0.04), [-2.17, 0.68, side * 0.62])
        add('red', roundedBox(0.08, 0.2, 0.3, 0.03), [2.15, 0.78, side * 0.62])
        add(paint, roundedBox(0.16, 0.1, 0.2, 0.03), [-0.85, 1, side * 0.93])
      }
      add('white', box(0.04, 0.11, 0.5), [-2.25, 0.45, 0])
      add('black', box(0.05, 0.12, 0.8), [-2.22, 0.62, 0])
    },
  }
}

/** How long a lorry is, in metres. */
export const LORRY = 8.9

/** A lorry for cold goods, along x. Its back is at 0, where the goods come out. */
export const lorry: Furniture = {
  kind: 'lorry',
  make: (add) => {
    add('white', roundedBox(6.6, 2.55, 2.5, 0.05), [3.35, 2.2, 0])
    add('sage', box(6.62, 0.5, 2.52), [3.35, 1.45, 0])
    for (const y of [0.95, 3.46]) add('aluminium', box(6.64, 0.07, 2.54), [3.35, y, 0])
    // What keeps the goods cold
    add('casing', roundedBox(0.5, 0.75, 1.7, 0.08), [6.9, 2.95, 0])
    for (let i = 0; i < 6; i++) add('dark', box(0.02, 0.05, 1.3), [7.16, 2.72 + i * 0.09, 0])
    add('bluePaint', roundedBox(1.75, 1.95, 2.3, 0.16), [7.98, 1.75, 0])
    add('carGlass', roundedBox(0.7, 0.85, 2.12, 0.1), [8.52, 2.14, 0])
    add('carGlass', roundedBox(0.9, 0.62, 2.34, 0.06), [8.05, 2.16, 0])
    add('black', box(8.4, 0.16, 0.9), [4.4, 0.78, 0])
    add('dark', roundedBox(0.2, 0.4, 2.2, 0.05), [8.82, 0.72, 0])
    for (const side of [-1, 1]) {
      add('chrome', roundedBox(0.06, 0.16, 0.3, 0.02), [8.92, 0.86, side * 0.85])
      for (const x of [1.5, 7.9]) addWheel(add, [x, side * 1.02], 0.48, 0.3)
    }
  },
}

/** A flat shape on the ground, for the lines of a car park. */
export const line = (long: number, wide: number): BufferGeometry =>
  new PlaneGeometry(long, wide).rotateX(-LYING)

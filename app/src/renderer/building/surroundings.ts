import { BufferGeometry, CylinderGeometry, Float32BufferAttribute, type Group } from 'three/webgpu'
import { cylinder, Parts, type Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import type { Block } from './plan'

/** How far the ground reaches to each side, and behind the building. */
const WIDTH = 600
const DEPTH = 420
const COLUMNS = 260
const ROWS = 90

/** The place at this share of the list. */
const placeIn = (places: readonly number[], share: number): number =>
  places[Math.round(share * (places.length - 1))] ?? 0

/**
 * The ground and the trees around the building, cut open along its front down to the rock. `pits` are
 * the basements, with their walls and floors: there is no ground in them.
 */
export function createSurroundings(
  site: Block,
  floor: number,
  pits: readonly Block[],
  materials: Materials,
): Group {
  const ground = new Parts()
  const middle = (site.from[0] + site.to[0]) / 2
  const half = (site.to[0] - site.from[0]) / 2
  // Just behind the cut of the building, or the two would flicker.
  const front = site.to[2] - 0.01
  const depth = site.to[2] - site.from[2]

  const heightAt = (x: number, z: number): number => {
    const beside = Math.max(0, Math.abs(x - middle) - half - 1)
    const behind = Math.max(0, front - z - depth - 1)
    // Flat along the building, and gentle hills further away.
    const hills = 0.2 * Math.sin(x * 0.45) + 0.16 * Math.sin(z * 0.6 + x * 0.2) + 0.12
    return floor - 0.12 + Math.min(1, Math.hypot(beside, behind) / 6) * hills
  }

  // Smaller pieces close to the building.
  const across = (u: number) => {
    const t = 2 * u - 1
    return middle + (0.15 * t + 0.85 * t ** 3) * (WIDTH / 2)
  }
  // Each side of a pit gets a line of its own, so that the ground ends right there.
  const withEdges = (places: number[], edges: number[]) =>
    [...places, ...edges.flatMap((it) => [it - 1e-3, it + 1e-3])].sort((a, b) => a - b)
  const columns = withEdges(
    Array.from({ length: COLUMNS + 1 }, (_, i) => across(i / COLUMNS)),
    pits.flatMap(({ from, to }) => [from[0], to[0]]),
  )
  const rows = withEdges(
    Array.from({ length: ROWS + 1 }, (_, i) => front - (i / ROWS) ** 2 * DEPTH),
    pits.map(({ from }) => from[2]),
  ).reverse()
  const pitAt = (x: number, z: number) =>
    pits.find(({ from, to }) => x > from[0] && x < to[0] && z > from[2])
  ground.add(
    'ground',
    grid(
      columns.length - 1,
      rows.length - 1,
      (u, v) => {
        const [x, z] = [placeIn(columns, u), placeIn(rows, v)]
        return [x, heightAt(x, z), z]
      },
      (column, row) => {
        const middleOf = (places: readonly number[], i: number) =>
          ((places[i] ?? 0) + (places[i + 1] ?? 0)) / 2
        return pitAt(middleOf(columns, column), middleOf(rows, row)) !== undefined
      },
    ),
  )
  const top = (x: number) => heightAt(x, front)
  const layers = [
    { name: 'ground', low: (x: number) => top(x) - 0.16 - 0.04 * Math.sin(x * 2.1) },
    { name: 'soil', low: (x: number) => floor - 1.5 + 0.2 * Math.sin(x * 0.7) },
    { name: 'rock', low: () => floor - 40 },
  ] as const
  const under = (x: number) => pitAt(x, front)?.from[1] ?? Infinity
  let above = top
  for (const { name, low } of layers) {
    const high = above
    ground.add(
      name,
      grid(columns.length - 1, 1, (u, v) => {
        const x = placeIn(columns, u)
        const [bottom, end] = [Math.min(low(x), under(x)), Math.min(high(x), under(x))]
        return [x, bottom + (end - bottom) * v, front]
      }),
    )
    above = low
  }

  // To the side of the building, or behind it.
  for (const [side, beside, behind, size] of [
    [-1, 3.4, 4, 1.25],
    [-1, 6.8, 8.5, 1.5],
    [-1, 10.5, 2.5, 1.1],
    [-1, 13, 13, 1.7],
    [1, 3.8, 6, 1.4],
    [1, 6.2, 2, 1.05],
    [1, 9.5, 10, 1.6],
    [1, 14.5, 5, 1.3],
    [-1, -2.5, depth + 6.5, 1.2],
    [-1, -6, depth + 10, 1.5],
    [1, -1.5, depth + 8, 1.35],
    [1, -5.2, depth + 13, 1.6],
    [1, 4, depth + 12, 1.7],
    [-1, 5, depth + 14, 1.65],
  ] as const) {
    const x = middle + side * (half + beside)
    const z = front - behind
    addSpruce(ground, [x, heightAt(x, z), z], size)
  }
  return ground.build(materials)
}

function addSpruce(tree: Parts, [x, y, z]: Point, size: number): void {
  tree.add('dark', cylinder(0.09 * size, 0.8 * size, 10), [x, y + 0.4 * size, z])
  const layers = 14
  for (let i = 0; i < layers; i++) {
    const radius = (1 - i / layers) ** 0.9 * 1.3 * size + 0.1
    const height = 0.85 * size
    tree.add('spruce', branches(radius, height, i * 1.7 + x), [x, y + (0.8 + i * 0.32) * size, z])
  }
}

/** A cone with a ragged edge that hangs down a little. */
function branches(radius: number, height: number, turn: number): BufferGeometry {
  const cone = new CylinderGeometry(0, radius, height, 60, 4, true)
  const position = cone.getAttribute('position')
  for (let i = 0; i < position.count; i++) {
    const [x, y, z] = [position.getX(i), position.getY(i), position.getZ(i)]
    const angle = Math.atan2(z, x)
    const out = Math.hypot(x, z) / radius
    const wave =
      (0.13 * Math.sin(angle * 9 + turn * 2.1) + 0.13 * Math.sin(angle * 20 + turn)) * out
    const sag = 0.2 * out - 0.09 * Math.sin(angle * 5 + turn) * out
    position.setXYZ(i, x * (1 + wave), y - sag * height, z * (1 + wave))
  }
  cone.computeVertexNormals()
  return cone
}

/** Snow on something flat at the height `on`. It is about `depth` deep, and thinner at the edges. */
export function snowBlanket({ from, to }: Block, on: number, depth: number): BufferGeometry {
  const [w, d] = [to[0] - from[0], to[2] - from[2]]
  // The rows closest to the edge make the round border.
  const at = (share: number, size: number) => {
    const border = Math.min(0.12, size / 4)
    if (share <= 0.1) return (share / 0.1) * border
    if (share >= 0.9) return size - ((1 - share) / 0.1) * border
    return border + ((share - 0.1) / 0.8) * (size - 2 * border)
  }
  return grid(30, 30, (u, v) => {
    const [x, z] = [from[0] + at(u, w), to[2] - at(v, d)]
    const toEdge = Math.min(u, 1 - u, v, 1 - v) / 0.1
    const round = Math.sqrt(1 - (1 - Math.min(1, toEdge)) ** 2)
    const drift = 0.8 + 0.2 * Math.sin(x * 1.3 + 0.4) * Math.cos(z * 1.7 + x * 0.6)
    return [x, on + depth * round * drift, z]
  })
}

/**
 * A surface of `columns` by `rows` pieces. `at` gives its shape for `u` and `v` from 0 to 1. A piece
 * is left out where `isHole` says so.
 */
function grid(
  columns: number,
  rows: number,
  at: (u: number, v: number) => Point,
  isHole: (column: number, row: number) => boolean = () => false,
): BufferGeometry {
  const positions: number[] = []
  const indices: number[] = []
  for (let row = 0; row <= rows; row++) {
    for (let column = 0; column <= columns; column++) {
      positions.push(...at(column / columns, row / rows))
      if (row === rows || column === columns) continue
      if (isHole(column, row)) continue
      const a = row * (columns + 1) + column
      const b = a + columns + 1
      indices.push(a, a + 1, b, b, a + 1, b + 1)
    }
  }
  const count = positions.length / 3
  const geometry = new BufferGeometry()
    .setAttribute('position', new Float32BufferAttribute(positions, 3))
    .setAttribute('uv', new Float32BufferAttribute(new Float32Array(count * 2), 2))
    .setIndex(indices)
  geometry.computeVertexNormals()
  return geometry
}

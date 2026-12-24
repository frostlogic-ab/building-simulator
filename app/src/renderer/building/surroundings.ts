import { BufferGeometry, Float32BufferAttribute, type Group } from 'three/webgpu'
import { cylinder, Parts, type Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import type { Block } from './plan'

export interface Surroundings {
  /** The ground, which shows grass when no snow lies on it, and the trees. */
  ground: Group
  /** The snow that lies on the trees. */
  treeSnow: Group
}

/** How far the ground reaches to each side, and behind the building. */
const WIDTH = 240
const DEPTH = 160

/** The ground around the building, cut open along its front down to the rock below it. */
export function createSurroundings(
  outline: Block,
  floor: number,
  materials: Materials,
): Surroundings {
  const ground = new Parts()
  const treeSnow = new Parts()
  const middle = (outline.from[0] + outline.to[0]) / 2
  const half = (outline.to[0] - outline.from[0]) / 2
  const front = outline.to[2]
  const depth = outline.to[2] - outline.from[2]

  const heightAt = (x: number, z: number): number => {
    const beside = Math.max(0, Math.abs(x - middle) - half - 1)
    const behind = Math.max(0, front - z - depth - 1)
    // Flat along the building, and gentle hills further away.
    const hills = 0.2 * Math.sin(x * 0.45) + 0.16 * Math.sin(z * 0.6 + x * 0.2) + 0.12
    return floor - 0.12 + Math.min(1, Math.hypot(beside, behind) / 6) * hills
  }

  ground.add(
    'ground',
    grid(110, 70, (u, v) => {
      const x = middle + (u - 0.5) * WIDTH
      const z = front - v * v * DEPTH
      return [x, heightAt(x, z), z]
    }),
  )
  const top = (x: number) => heightAt(x, front)
  const layers = [
    { name: 'ground', low: (x: number) => top(x) - 0.16 - 0.04 * Math.sin(x * 2.1) },
    { name: 'soil', low: (x: number) => floor - 1.5 + 0.2 * Math.sin(x * 0.7) },
    { name: 'rock', low: () => floor - 40 },
  ] as const
  let above = top
  for (const { name, low } of layers) {
    const high = above
    ground.add(
      name,
      grid(400, 1, (u, v) => {
        const x = middle + (u - 0.5) * WIDTH
        return [x, low(x) + (high(x) - low(x)) * v, front]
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
    addSpruce(ground, treeSnow, [x, heightAt(x, z), z], size)
  }
  return { ground: ground.build(materials), treeSnow: treeSnow.build(materials) }
}

function addSpruce(tree: Parts, snow: Parts, [x, y, z]: Point, size: number): void {
  tree.add('dark', cylinder(0.09 * size, 0.8 * size, 10), [x, y + 0.4 * size, z])
  const layers = 11
  for (let i = 0; i < layers; i++) {
    const radius = (1 - i / layers) ** 0.85 * 1.35 * size + 0.1
    const height = 0.95 * size
    const at: Point = [x, y + (0.85 + i * 0.4) * size, z]
    const turn = i * 1.7 + x
    tree.add('spruce', branches(radius, height, turn), at)
    // The snow that lies on the branches, not on all of them.
    snow.add('snow', branches(radius * 0.86, height * 0.9, turn + 0.13, 0.5), [x, at[1] + 0.07, z])
  }
}

/** A cone with a ragged edge. With `gaps`, that share of it reaches less far. */
function branches(radius: number, height: number, turn: number, gaps = 0): BufferGeometry {
  const cone = cylinder(radius, height, 34, 0)
  const position = cone.getAttribute('position')
  for (let i = 0; i < position.count; i++) {
    if (position.getY(i) > 0) continue
    const angle = Math.atan2(position.getZ(i), position.getX(i))
    const spike = 0.5 + 0.5 * Math.sin(Math.round((angle * 17) / Math.PI) * 2.6 + turn * 5)
    const bare = Math.sin(angle * 3 + turn * 4) < gaps * 2 - 1 ? 1 - gaps : 1
    const reach = (0.66 + 0.34 * spike) * bare
    position.setX(i, position.getX(i) * reach)
    position.setZ(i, position.getZ(i) * reach)
    position.setY(i, position.getY(i) * reach - 0.12 * spike * radius)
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

/** A surface of `columns` by `rows` pieces. `at` gives its shape for `u` and `v` from 0 to 1. */
function grid(columns: number, rows: number, at: (u: number, v: number) => Point): BufferGeometry {
  const positions: number[] = []
  const indices: number[] = []
  for (let row = 0; row <= rows; row++) {
    for (let column = 0; column <= columns; column++) {
      positions.push(...at(column / columns, row / rows))
      if (row === rows || column === columns) continue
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

import { BufferGeometry, Float32BufferAttribute } from 'three/webgpu'
import { box, type Parts, type Point } from '../scene/geometry'
import type { MaterialName } from '../scene/materials'
import type { Block } from './plan'

/** Adds a block along the axes. One without a size is left out. */
export function fill(parts: Parts, material: MaterialName, { from, to }: Block): void {
  const size = [to[0] - from[0], to[1] - from[1], to[2] - from[2]] as const
  if (Math.min(...size) < 1e-4) return
  parts.add(material, box(...size), [
    (from[0] + to[0]) / 2,
    (from[1] + to[1]) / 2,
    (from[2] + to[2]) / 2,
  ])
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

interface GridOptions {
  /** A piece is left out where this says so. */
  isHole?: (column: number, row: number) => boolean
  /** Where all of a flat surface looks. Without it, it is calculated for each corner. */
  normal?: Point
}

/** A surface of `columns` by `rows` pieces. `at` gives its shape for `u` and `v` from 0 to 1. */
export function grid(
  columns: number,
  rows: number,
  at: (u: number, v: number) => Point,
  { isHole = () => false, normal }: GridOptions = {},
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
  if (!normal) geometry.computeVertexNormals()
  else {
    const normals = Array.from({ length: count }, () => normal).flat()
    geometry.setAttribute('normal', new Float32BufferAttribute(normals, 3))
  }
  return geometry
}

/**
 * A solid with the same cross-section from `from` to `to`. `section` goes around it without any
 * inward corner, and `place` puts one of its points where it is, that far along the solid.
 */
export function prism(
  section: readonly (readonly [number, number])[],
  [from, to]: readonly [number, number],
  place: (point: readonly [number, number], along: number) => Point,
): BufferGeometry {
  const near = section.map((point) => place(point, from))
  const far = section.map((point) => place(point, to))
  const middle = [...near, ...far].reduce<Point>(
    (sum, it) => [sum[0] + it[0], sum[1] + it[1], sum[2] + it[2]],
    [0, 0, 0],
  )
  const count = 2 * section.length
  const positions: number[] = []
  const triangle = (a: Point, b: Point, c: Point) => {
    // It looks away from the middle of the solid, whichever way the section goes around.
    const [u, v] = [
      [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
      [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
    ] as [Point, Point]
    const normal = [
      u[1] * v[2] - u[2] * v[1],
      u[2] * v[0] - u[0] * v[2],
      u[0] * v[1] - u[1] * v[0],
    ] as const
    const outwards =
      normal[0] * (a[0] - middle[0] / count) +
      normal[1] * (a[1] - middle[1] / count) +
      normal[2] * (a[2] - middle[2] / count)
    positions.push(...a, ...(outwards > 0 ? [...b, ...c] : [...c, ...b]))
  }
  for (const end of [near, far]) {
    end.slice(2).forEach((point, i) => {
      const [first, before] = [end[0], end[i + 1]]
      if (first && before) triangle(first, before, point)
    })
  }
  near.forEach((a, i) => {
    const next = (i + 1) % near.length
    const [b, c, d] = [near[next], far[i], far[next]]
    if (!b || !c || !d) return
    triangle(a, b, d)
    triangle(a, d, c)
  })
  const geometry = new BufferGeometry()
    .setAttribute('position', new Float32BufferAttribute(positions, 3))
    .setAttribute('uv', new Float32BufferAttribute(new Float32Array((positions.length / 3) * 2), 2))
  geometry.computeVertexNormals()
  return geometry
}

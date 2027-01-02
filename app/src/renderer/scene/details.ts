import { Box3, type BufferGeometry, Vector3 } from 'three/webgpu'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'

/** What is so small in a shape that it can be left out from far away, such as the clips of a pipe. */
export interface Details {
  /** How large they look, in metres from the middle to the edge. It is that of the largest one. */
  readonly size: number
  /** Where they are in the index of the shape. */
  readonly pieces: readonly (readonly [start: number, count: number])[]
}

/** A shape that is smaller than this, from its middle to its edge in metres, is a detail. */
const SMALL = 0.05

/**
 * Details of one shape that are near each other. A pipe can be as long as a store, so its clips at the far
 * end are left out while those close by are drawn.
 */
export interface Cluster {
  /** The space around them, as the shape sees it. */
  readonly around: Box3
  readonly pieces: Details['pieces']
}

/** The details within a cube of so many metres are in one cluster. */
const CELL = 6

export const detailsOf = (shape: BufferGeometry): Details | undefined =>
  shape.userData['details'] as Details | undefined

const found = new WeakMap<BufferGeometry, readonly Cluster[]>()

/** The details of the shape, by where they are. */
export function clustersOf(shape: BufferGeometry): readonly Cluster[] {
  const known = found.get(shape)
  if (known) return known
  const { index, attributes } = shape
  const position = attributes['position']
  const cells = new Map<string, { around: Box3; pieces: (readonly [number, number])[] }>()
  const at = new Vector3()
  for (const piece of detailsOf(shape)?.pieces ?? []) {
    if (!position) break
    const [start, count] = piece
    const own = new Box3()
    for (let i = start; i < start + count; i++) {
      own.expandByPoint(at.fromBufferAttribute(position, index?.getX(i) ?? i))
    }
    const cell = own
      .getCenter(at)
      .toArray()
      .map((it) => Math.floor(it / CELL))
      .join(' ')
    const { around, pieces } = cells.get(cell) ?? { around: new Box3(), pieces: [] }
    around.union(own)
    pieces.push(piece)
    cells.set(cell, { around, pieces })
  }
  const clusters = [...cells.values()]
  found.set(shape, clusters)
  return clusters
}

/** Says that all of the shape is a detail that looks so large. */
export function markDetail(shape: BufferGeometry, size: number): BufferGeometry {
  const details: Details = { size, pieces: [[0, countOf(shape)]] }
  // A copy of a shape shares this with it, so it is never changed.
  shape.userData = { ...shape.userData, details }
  return shape
}

/** Says so of a shape that is small. */
export function markSmall(shape: BufferGeometry): void {
  if (detailsOf(shape)) return
  shape.computeBoundingSphere()
  const size = shape.boundingSphere?.radius ?? 0
  if (size > 0 && size < SMALL) markDetail(shape, size)
}

/** Makes one shape of many, which still knows what its details are. */
export function mergeShapes(shapes: readonly BufferGeometry[]): BufferGeometry {
  const merged = mergeGeometries([...shapes])
  const pieces: (readonly [number, number])[] = []
  let [size, before] = [0, 0]
  for (const shape of shapes) {
    const details = detailsOf(shape)
    if (details) size = Math.max(size, details.size)
    for (const [start, count] of details?.pieces ?? []) pieces.push([before + start, count])
    before += countOf(shape)
  }
  if (pieces.length > 0) merged.userData = { details: { size, pieces } satisfies Details }
  return merged
}

export const countOf = ({ index, attributes }: BufferGeometry): number =>
  index?.count ?? attributes['position']?.count ?? 0

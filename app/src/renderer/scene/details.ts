import type { BufferGeometry } from 'three/webgpu'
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

export const detailsOf = (shape: BufferGeometry): Details | undefined =>
  shape.userData['details'] as Details | undefined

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

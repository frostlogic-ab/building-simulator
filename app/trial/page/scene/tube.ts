import { BufferGeometry, Float32BufferAttribute, Vector3 } from 'three/webgpu'
import type { Point } from '../polyline'

/**
 * A round tube along a line. The texture coordinates are metres from the start, and the way
 * around from 0 to 1.
 */
export function tube(line: readonly Point[], radius: number, segments: number): BufferGeometry {
  const points = line.map((point) => new Vector3(...point))
  const positions: number[] = []
  const normals: number[] = []
  const uvs: number[] = []
  const indices: number[] = []
  const tangent = new Vector3()
  const across = new Vector3()
  const side = new Vector3()
  let metres = 0

  points.forEach((point, i) => {
    const before = points[i - 1] ?? point
    const after = points[i + 1] ?? point
    tangent.subVectors(after, before).normalize()
    // Carry the direction along, so the tube does not twist in bends.
    if (i === 0) across.set(Math.abs(tangent.y) > 0.9 ? 1 : 0, Math.abs(tangent.y) > 0.9 ? 0 : 1, 0)
    across.addScaledVector(tangent, -across.dot(tangent)).normalize()
    side.crossVectors(tangent, across)
    metres += point.distanceTo(before)

    for (let k = 0; k <= segments; k++) {
      const angle = (k / segments) * Math.PI * 2
      const normal = across
        .clone()
        .multiplyScalar(Math.cos(angle))
        .addScaledVector(side, Math.sin(angle))
      positions.push(...point.clone().addScaledVector(normal, radius).toArray())
      normals.push(...normal.toArray())
      uvs.push(metres, k / segments)
      if (i > 0 && k < segments) {
        const a = (i - 1) * (segments + 1) + k
        const b = a + segments + 1
        indices.push(a, a + 1, b, b, a + 1, b + 1)
      }
    }
  })

  return new BufferGeometry()
    .setAttribute('position', new Float32BufferAttribute(positions, 3))
    .setAttribute('normal', new Float32BufferAttribute(normals, 3))
    .setAttribute('uv', new Float32BufferAttribute(uvs, 2))
    .setIndex(indices)
}

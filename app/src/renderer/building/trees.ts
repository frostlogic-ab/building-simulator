import {
  type BufferGeometry,
  BufferGeometry as Geometry,
  CylinderGeometry,
  Float32BufferAttribute,
  Quaternion,
  Vector3,
} from 'three/webgpu'
import { cylinder, type Parts, type Piece } from '../scene/geometry'
import { randomFrom, type Random } from './random'

const TIERS = 13

/** A spruce about six metres high. Each of the kinds has other branches. */
export const spruces: readonly Piece[] = [0.4, 2.2, 4.1].map((turn, i) => ({
  kind: `spruce-${String(i)}`,
  make: (parts) => {
    parts.add('twig', cylinder(0.11, 1.4, 8, 0.08), [0, 0.6, 0])
    for (let tier = 0; tier < TIERS; tier++) {
      const share = tier / TIERS
      const radius = (1 - share) ** 0.9 * 1.32 + 0.08
      parts.add('spruce', branches(radius, 0.82, tier * 1.7 + turn), [0, 0.85 + tier * 0.38, 0])
    }
  },
}))

/** A cone with a ragged edge that hangs down a little. */
function branches(radius: number, height: number, turn: number): BufferGeometry {
  const cone = new CylinderGeometry(0, radius, height, 54, 4, true)
  const position = cone.getAttribute('position')
  for (let i = 0; i < position.count; i++) {
    const [x, y, z] = [position.getX(i), position.getY(i), position.getZ(i)]
    const angle = Math.atan2(z, x)
    const out = Math.hypot(x, z) / radius
    const wave =
      (0.2 * Math.sin(angle * 8 + turn * 2.1) + 0.12 * Math.sin(angle * 17 + turn * 3)) * out
    const sag = 0.24 * out - 0.12 * Math.sin(angle * 5 + turn) * out
    position.setXYZ(i, x * (1 + wave), y - sag * height, z * (1 + wave))
  }
  cone.computeVertexNormals()
  return cone
}

/** A birch about seven metres high. It has its leaves only in summer, which its material knows. */
export const birches: readonly Piece[] = [3, 8, 21].map((seed) => ({
  kind: `birch-${String(seed)}`,
  make: (parts) => {
    const random = randomFrom(seed)
    const leaves: Vector3[] = []
    const lean = new Vector3(random(-0.07, 0.07), 1, random(-0.07, 0.07)).normalize()
    addLimb(parts, new Vector3(0, -0.1, 0), lean, random(2, 2.4), 0.1, 4, random, leaves)
    parts.add('birchLeaf', leavesAt(leaves, random))
  },
}))

/** A branch with the ones that grow from it, down to the thinnest ones with the leaves. */
function addLimb(
  parts: Parts,
  from: Vector3,
  direction: Vector3,
  length: number,
  radius: number,
  depth: number,
  random: Random,
  leaves: Vector3[],
): void {
  const end = from.clone().addScaledVector(direction, length)
  const limb = new CylinderGeometry(radius * 0.62, radius, length, depth > 2 ? 8 : 4)
  limb.translate(0, length / 2, 0)
  limb.applyQuaternion(new Quaternion().setFromUnitVectors(new Vector3(0, 1, 0), direction))
  parts.add(depth > 2 ? 'bark' : 'twig', limb, from.toArray())
  if (depth <= 1) {
    for (let i = 0; i < 4; i++) leaves.push(from.clone().lerp(end, random(0.25, 1.1)))
  }
  if (depth === 0) return
  for (let i = 0; i < 3; i++) {
    const next = direction
      .clone()
      .add(new Vector3(random(-0.75, 0.75), random(-0.05, 0.4), random(-0.75, 0.75)))
      .normalize()
    const start = i === 0 ? end : from.clone().lerp(end, random(0.55, 1))
    addLimb(parts, start, next, length * random(0.6, 0.8), radius * 0.58, depth - 1, random, leaves)
  }
}

const LEAVES_PER_PLACE = 7

/** Small leaves around each of the places. The first texture coordinate of each is random. */
function leavesAt(places: readonly Vector3[], random: Random): BufferGeometry {
  const positions: number[] = []
  const normals: number[] = []
  const uvs: number[] = []
  const indices: number[] = []
  const [across, up, normal, at] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()]
  for (const place of places) {
    for (let i = 0; i < LEAVES_PER_PLACE; i++) {
      const size = random(0.05, 0.1)
      at.set(random(-0.28, 0.28), random(-0.32, 0.18), random(-0.28, 0.28)).add(place)
      across.set(random(-1, 1), random(-0.4, 0.4), random(-1, 1)).normalize()
      up.set(random(-0.5, 0.5), 1, random(-0.5, 0.5)).cross(across).normalize()
      // As if the leaves together were round, which looks softer than each on its own.
      normal.set(at.x - place.x, 0.35, at.z - place.z).normalize()
      const first = positions.length / 3
      const number = random()
      for (const [a, b] of [
        [-1, 0],
        [0, -0.8],
        [1, 0],
        [0, 0.8],
      ] as const) {
        const corner = at
          .clone()
          .addScaledVector(across, a * size)
          .addScaledVector(up, b * size)
        positions.push(...corner.toArray())
        normals.push(...normal.toArray())
        uvs.push(number, 0)
      }
      indices.push(first, first + 1, first + 2, first, first + 2, first + 3)
    }
  }
  return new Geometry()
    .setAttribute('position', new Float32BufferAttribute(positions, 3))
    .setAttribute('normal', new Float32BufferAttribute(normals, 3))
    .setAttribute('uv', new Float32BufferAttribute(uvs, 2))
    .setIndex(indices)
}

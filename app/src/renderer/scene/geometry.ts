import {
  BoxGeometry,
  BufferGeometry,
  CylinderGeometry,
  Euler,
  Float32BufferAttribute,
  Group,
  InstancedBufferAttribute,
  InstancedMesh,
  Matrix4,
  Mesh,
  Quaternion,
  SphereGeometry,
  TorusGeometry,
  Vector3,
} from 'three/webgpu'
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js'
import { markSmall, mergeShapes } from './details'
import {
  castsShadow,
  isSeeThrough,
  type MaterialName,
  type Materials,
  paintOf,
  tileSize,
} from './materials'

/** A place or a direction, in metres: x to the east, y up, z to the south. */
export type Point = readonly [x: number, y: number, z: number]

export const box = (w: number, h: number, d: number) => new BoxGeometry(w, h, d)
export const roundedBox = (w: number, h: number, d: number, radius = 0.02) =>
  new RoundedBoxGeometry(w, h, d, 2, radius)
/** A cylinder along y. With `top` it narrows to another radius. */
export const cylinder = (radius: number, length: number, segments = 24, top = radius) =>
  new CylinderGeometry(top, radius, length, segments)
export const sphere = (radius: number, segments = 24) =>
  new SphereGeometry(radius, segments, segments / 2)
export const torus = (radius: number, thickness: number) =>
  new TorusGeometry(radius, thickness, 10, 36)

const NOWHERE: Point = [0, 0, 0]

const distance = (a: Point, b: Point) => Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2])

const between = (a: Point, b: Point, t: number): Point => [
  a[0] + (b[0] - a[0]) * t,
  a[1] + (b[1] - a[1]) * t,
  a[2] + (b[2] - a[2]) * t,
]

export const lengthOf = (line: readonly Point[]): number =>
  line.reduce((sum, point, i) => sum + distance(line[i - 1] ?? point, point), 0)

/** So many points along the line, all as far from each other. */
export function spacedEvenly(line: readonly Point[], count: number): Point[] {
  const step = lengthOf(line) / (count - 1)
  let [next, passed] = [1, 0]
  return Array.from({ length: count }, (_, i) => {
    for (;;) {
      const [from, to] = [line[next - 1], line[next]]
      if (!from || !to) return line[line.length - 1] ?? NOWHERE
      const piece = distance(from, to)
      if (passed + piece >= i * step || next === line.length - 1) {
        return piece === 0 ? to : between(from, to, Math.min(1, (i * step - passed) / piece))
      }
      passed += piece
      next += 1
    }
  })
}

const STEPS_PER_CORNER = 8

/** Replaces every corner by a curve that starts at most `radius` metres before the corner. */
export function roundCorners(
  route: readonly Point[],
  radius: number,
  steps = STEPS_PER_CORNER,
): Point[] {
  const rounded = route.flatMap((corner, i) => {
    const before = route[i - 1]
    const after = route[i + 1]
    if (!before || !after) return [corner]
    // Two corners that share a short piece get at most half of it each.
    const reach = Math.min(radius, distance(before, corner) / 2, distance(corner, after) / 2)
    if (reach === 0) return [corner]
    const start = between(corner, before, reach / distance(before, corner))
    const end = between(corner, after, reach / distance(corner, after))
    return Array.from({ length: steps + 1 }, (_, step) => {
      const t = step / steps
      return between(between(start, corner, t), between(corner, end, t), t)
    })
  })
  return rounded.filter((point, i) => {
    const previous = rounded[i - 1]
    return !previous || distance(previous, point) > 1e-4
  })
}

/** One point of a cross-section: where it is, and which way the surface looks there. */
interface Rim {
  across: number
  up: number
  normal: readonly [across: number, up: number]
}

/**
 * Pulls a cross-section along a line and closes both ends. The rims go from up towards across, and
 * the last one is where the first one is. The texture coordinates are metres from the start, and
 * the way around from 0 to 1.
 */
function sweep(line: readonly Point[], rims: readonly Rim[]): BufferGeometry {
  const positions: number[] = []
  const normals: number[] = []
  const uvs: number[] = []
  const indices: number[] = []
  const add = (at: Vector3, normal: Vector3, u: number, v: number) => {
    positions.push(...at.toArray())
    normals.push(...normal.toArray())
    uvs.push(u, v)
  }

  const points = line.map((point) => new Vector3(...point))
  const up = new Vector3()
  let metres = 0
  const rings = points.map((point, i) => {
    const before = points[i - 1] ?? point
    const forward = new Vector3().subVectors(points[i + 1] ?? point, before).normalize()
    if (i === 0) up.set(0, 1, 0)
    if (i === 0 && Math.abs(forward.y) > 0.9) up.set(0, 0, -1)
    // Carry the direction along, so the cross-section does not twist in bends.
    up.addScaledVector(forward, -up.dot(forward)).normalize()
    const across = new Vector3().crossVectors(forward, up)
    const towards = (toAcross: number, toUp: number) =>
      across.clone().multiplyScalar(toAcross).addScaledVector(up, toUp)
    metres += point.distanceTo(before)
    return {
      metres,
      forward,
      corners: rims.map((rim) => towards(rim.across, rim.up).add(point)),
      normals: rims.map((rim) => towards(...rim.normal)),
    }
  })

  rings.forEach((ring, i) => {
    ring.corners.forEach((corner, k) => {
      const normal = ring.normals[k] ?? ring.forward
      add(corner, normal, ring.metres, k / (rims.length - 1))
      if (i === 0 || k === rims.length - 1) return
      const a = (i - 1) * rims.length + k
      const b = a + rims.length
      indices.push(a, a + 1, b, b, a + 1, b + 1)
    })
  })

  for (const [ring, facing] of [
    [rings.at(0), -1],
    [rings.at(-1), 1],
  ] as const) {
    if (!ring) continue
    const first = positions.length / 3
    const normal = ring.forward.clone().multiplyScalar(facing)
    ring.corners.forEach((corner, k) => {
      add(corner, normal, ring.metres, k / (rims.length - 1))
      if (k === 0 || k === rims.length - 1) return
      if (facing === 1) indices.push(first, first + k, first + k + 1)
      else indices.push(first, first + k + 1, first + k)
    })
  }

  return new BufferGeometry()
    .setAttribute('position', new Float32BufferAttribute(positions, 3))
    .setAttribute('normal', new Float32BufferAttribute(normals, 3))
    .setAttribute('uv', new Float32BufferAttribute(uvs, 2))
    .setIndex(indices)
}

/** A round pipe. Its corners are bends with `bend` metres from the middle of the pipe. */
export function pipe(
  route: readonly Point[],
  radius: number,
  bend = radius * 3,
  segments = 20,
): BufferGeometry {
  const rims = Array.from({ length: segments + 1 }, (_, k): Rim => {
    const angle = (k / segments) * Math.PI * 2
    const [across, up] = [Math.sin(angle), Math.cos(angle)]
    return { across: across * radius, up: up * radius, normal: [across, up] }
  })
  return sweep(roundCorners(route, bend), rims)
}

/**
 * A rectangular duct. Its corners are bends with `bend` metres from the middle of the duct. A duct
 * that starts horizontally has its height upwards, and one that starts vertically to the north.
 */
export function duct(
  route: readonly Point[],
  width: number,
  height: number,
  bend = Math.max(width, height),
): BufferGeometry {
  const [w, h] = [width / 2, height / 2]
  const rims: Rim[] = [
    { across: -w, up: h, normal: [0, 1] },
    { across: w, up: h, normal: [0, 1] },
    { across: w, up: h, normal: [1, 0] },
    { across: w, up: -h, normal: [1, 0] },
    { across: w, up: -h, normal: [0, -1] },
    { across: -w, up: -h, normal: [0, -1] },
    { across: -w, up: -h, normal: [-1, 0] },
    { across: -w, up: h, normal: [-1, 0] },
  ]
  return sweep(roundCorners(route, bend), rims)
}

const placement = (position: Point, rotation: Point): Matrix4 =>
  new Matrix4().compose(
    new Vector3(...position),
    new Quaternion().setFromEuler(new Euler(...rotation)),
    new Vector3(1, 1, 1),
  )

/**
 * Collects parts and merges all that share a material into one mesh, because each mesh costs time
 * in every frame. Use one collector for each group that moves or fades by itself.
 */
export class Parts {
  private readonly byMaterial = new Map<MaterialName, BufferGeometry[]>()

  add(
    material: MaterialName,
    shape: BufferGeometry,
    position: Point = NOWHERE,
    rotation: Point = NOWHERE,
  ): this {
    const part = shape.clone().applyMatrix4(placement(position, rotation))
    for (const name of Object.keys(part.attributes)) {
      if (!['position', 'normal', 'uv'].includes(name)) part.deleteAttribute(name)
    }
    // Only shapes that all have an index can be merged.
    if (!part.index) part.setIndex([...Array(part.getAttribute('position').count).keys()])
    markSmall(part)
    const parts = this.byMaterial.get(material) ?? []
    parts.push(part)
    this.byMaterial.set(material, parts)
    return this
  }

  /** Adds everything in `other` once at each place. */
  addAll(other: Parts, places: readonly Matrix4[]): void {
    for (const [name, shapes] of other.byMaterial) {
      const parts = this.byMaterial.get(name) ?? []
      for (const place of places) {
        parts.push(...shapes.map((shape) => shape.clone().applyMatrix4(place)))
      }
      this.byMaterial.set(name, parts)
    }
  }

  /** Takes out the materials of which there are fewer triangles than this, and gives them. */
  takeSimple(triangles: number): Parts {
    const simple = new Parts()
    // Plain colours are drawn in one go anyway: see `mergePaint`.
    const sharedBy = (name: MaterialName) => paintOf(name)?.into ?? name
    const counts = new Map<string, number>()
    for (const [name, shapes] of this.byMaterial) {
      const all = shapes.reduce((sum, { index }) => sum + (index?.count ?? 0) / 3, 0)
      counts.set(sharedBy(name), (counts.get(sharedBy(name)) ?? 0) + all)
    }
    for (const [name, shapes] of this.byMaterial) {
      if ((counts.get(sharedBy(name)) ?? 0) >= triangles) continue
      simple.byMaterial.set(name, shapes)
      this.byMaterial.delete(name)
    }
    return simple
  }

  /** One mesh for each material, that is drawn at all places in one go. */
  repeat(materials: Materials, places: readonly Matrix4[]): Mesh[] {
    // The meshes share their places, so that `mergePaint` knows which belong together.
    const matrices = new InstancedBufferAttribute(new Float32Array(places.length * 16), 16)
    places.forEach((place, i) => {
      place.toArray(matrices.array, i * 16)
    })
    return this.build(materials).children.map((child) => {
      const { geometry, material, name, castShadow, receiveShadow, renderOrder } = child as Mesh
      const mesh = new InstancedMesh(geometry, material, places.length)
      mesh.instanceMatrix = matrices
      return Object.assign(mesh, { name, castShadow, receiveShadow, renderOrder })
    })
  }

  build(materials: Materials): Group {
    const group = new Group()
    for (const [name, parts] of this.byMaterial) {
      const geometry = mergeShapes(parts)
      const metres = tileSize(name)
      if (metres) textureInMetres(geometry, metres)
      const mesh = new Mesh(geometry, materials[name])
      mesh.name = name
      mesh.castShadow = castsShadow(name)
      mesh.receiveShadow = castsShadow(name)
      // After the glass of faded groups, which cannot be sorted by distance either.
      if (isSeeThrough(name)) mesh.renderOrder = 2
      group.add(mesh)
    }
    return group
  }
}

/** Fewer than this are merged with the rest, because a mesh of their own would cost more. */
const FEWEST_TO_REPEAT = 3
/** So is what has fewer triangles than this in one piece, however many there are. */
const FEWEST_TRIANGLES = 150

/** Something that can stand in many places. Everything with the same `kind` looks the same. */
export interface Piece {
  readonly kind: string
  readonly make: (parts: Parts) => void
}

/**
 * Collects pieces, and draws all of one kind in one go, however many there are. It is for things
 * that repeat, such as chairs. What is simple in many kinds, such as the boards of shelves, is drawn in one
 * go for all of them. Use one collector for each group that fades by itself.
 */
export class Pieces {
  private readonly byKind = new Map<string, { piece: Piece; places: Matrix4[] }>()

  /** Turns the piece around its own middle, in radians, and makes it `size` times as large. */
  add(piece: Piece, at: Point, turn = 0, size = 1): this {
    const { places } = this.byKind.get(piece.kind) ?? { places: [] }
    const place = placement(at, [0, turn, 0]).scale(new Vector3(size, size, size))
    this.byKind.set(piece.kind, { piece, places: [...places, place] })
    return this
  }

  build(materials: Materials): Group {
    const [merged, simple] = [new Parts(), new Parts()]
    const repeated: Mesh[] = []
    for (const { piece, places } of this.byKind.values()) {
      const parts = new Parts()
      piece.make(parts)
      if (places.length < FEWEST_TO_REPEAT) {
        merged.addAll(parts, places)
        continue
      }
      simple.addAll(parts.takeSimple(FEWEST_TRIANGLES), places)
      repeated.push(...parts.repeat(materials, places))
    }
    const group = merged.build(materials)
    const meshes = simple.build(materials).children
    // As glass, so many bright edges would hide what is behind them.
    for (const mesh of meshes) mesh.userData['edgeless'] = true
    if (repeated.length + meshes.length > 0) group.add(...meshes, ...repeated)
    return group
  }
}

/** Texture coordinates from the position, seen along the axis that each face looks at. */
function textureInMetres(geometry: BufferGeometry, metres: number): void {
  const position = geometry.getAttribute('position')
  const normal = geometry.getAttribute('normal')
  const uv = geometry.getAttribute('uv')
  for (let i = 0; i < position.count; i++) {
    const x = Math.abs(normal.getX(i))
    const y = Math.abs(normal.getY(i))
    const z = Math.abs(normal.getZ(i))
    const seenFromAbove = y >= x && y >= z
    const seenFromTheSide = !seenFromAbove && x > z
    const u = seenFromTheSide ? position.getZ(i) : position.getX(i)
    const v = seenFromAbove ? position.getZ(i) : position.getY(i)
    uv.setXY(i, u / metres, v / metres)
  }
}

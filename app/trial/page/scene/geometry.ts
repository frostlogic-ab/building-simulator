import {
  BoxGeometry,
  type BufferGeometry,
  CapsuleGeometry,
  CylinderGeometry,
  Euler,
  Float32BufferAttribute,
  Group,
  Matrix4,
  Mesh,
  PlaneGeometry,
  Quaternion,
  SphereGeometry,
  TorusGeometry,
  Vector3,
} from 'three/webgpu'
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import type { Point } from '../polyline'
import { castsShadow, type MaterialName, type Materials, tileSize } from './materials'

export const box = (w: number, h: number, d: number) => new BoxGeometry(w, h, d)
export const roundedBox = (w: number, h: number, d: number, radius = 0.02) =>
  new RoundedBoxGeometry(w, h, d, 2, radius)
/** A cylinder along y. */
export const cylinder = (radius: number, length: number, segments = 24) =>
  new CylinderGeometry(radius, radius, length, segments)
export const sphere = (radius: number, segments = 24) =>
  new SphereGeometry(radius, segments, segments / 2)
export const torus = (radius: number, thickness: number) =>
  new TorusGeometry(radius, thickness, 10, 36)
export const capsule = (radius: number, length: number) =>
  new CapsuleGeometry(radius, length, 10, 32)
export const plane = (w: number, h: number) => new PlaneGeometry(w, h)

export const QUARTER = Math.PI / 2

const place = (position: Point, rotation: Point): Matrix4 =>
  new Matrix4().compose(
    new Vector3(...position),
    new Quaternion().setFromEuler(new Euler(...rotation)),
    new Vector3(1, 1, 1),
  )

/** Collects shapes and merges all that share a material into one mesh, to keep draw calls few. */
export class Shapes {
  private readonly byMaterial = new Map<MaterialName, BufferGeometry[]>()

  constructor(private readonly origin: Point = [0, 0, 0]) {}

  add(shape: BufferGeometry, material: MaterialName, position: Point, rotation: Point = [0, 0, 0]) {
    const [x, y, z] = this.origin
    const geometry = (shape.index ? shape.toNonIndexed() : shape.clone()).applyMatrix4(
      place([x + position[0], y + position[1], z + position[2]], rotation),
    )
    for (const name of Object.keys(geometry.attributes)) {
      if (!['position', 'normal', 'uv'].includes(name)) geometry.deleteAttribute(name)
    }
    const shapes = this.byMaterial.get(material) ?? []
    shapes.push(geometry)
    this.byMaterial.set(material, shapes)
    return this
  }

  /** The same collector, with positions measured from `origin`. */
  at(origin: Point): Shapes {
    const [x, y, z] = this.origin
    const moved = new Shapes([x + origin[0], y + origin[1], z + origin[2]])
    Object.assign(moved, { byMaterial: this.byMaterial })
    return moved
  }

  build(materials: Materials): Group {
    const group = new Group()
    for (const [name, shapes] of this.byMaterial) {
      const geometry = mergeGeometries(shapes)
      const metres = tileSize(name)
      if (metres) textureInMetres(geometry, metres)
      const mesh = new Mesh(geometry, materials[name])
      mesh.name = name
      mesh.castShadow = castsShadow(name)
      mesh.receiveShadow = castsShadow(name)
      group.add(mesh)
    }
    return group
  }
}

/** Texture coordinates from the position, seen along the axis each face looks at. */
function textureInMetres(geometry: BufferGeometry, metres: number): void {
  const position = geometry.getAttribute('position')
  const normal = geometry.getAttribute('normal')
  const uv: number[] = []
  for (let i = 0; i < position.count; i++) {
    const [nx, ny, nz] = [normal.getX(i), normal.getY(i), normal.getZ(i)].map(Math.abs) as [
      number,
      number,
      number,
    ]
    const [x, y, z] = [position.getX(i), position.getY(i), position.getZ(i)]
    if (ny >= nx && ny >= nz) uv.push(x / metres, z / metres)
    else if (nx > nz) uv.push(z / metres, y / metres)
    else uv.push(x / metres, y / metres)
  }
  geometry.setAttribute('uv', new Float32BufferAttribute(uv, 2))
}

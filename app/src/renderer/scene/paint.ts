import {
  Box3,
  BufferAttribute,
  type BufferGeometry,
  InstancedMesh,
  Matrix4,
  Mesh,
  type Object3D,
  Vector3,
} from 'three/webgpu'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { type MaterialName, type Materials, paintOf } from './materials'

/** The materials that several paints can share. */
type Merged = Extract<MaterialName, 'painted' | 'paintedCut'>

/** Keeps a group whole in `mergePaint`, because it moves, fades or disappears by itself. */
export function keepApart(group: Object3D): void {
  group.userData['apart'] = true
}

/**
 * Merges the meshes of one thing that differ only in their colour and how they shine, also those in
 * different groups of it. Each mesh costs time in every frame, whatever its size, and a machine is made
 * of many parts in about ten materials. It looks the same as before. What `keepApart` has marked is
 * merged by itself. Its place in the thing must not change before this.
 */
export function mergePaint(thing: Object3D, materials: Materials): void {
  thing.updateWorldMatrix(true, true)
  const alike = new Map<string, { into: Merged; meshes: Mesh[] }>()
  const apart: Object3D[] = []
  const collect = (object: Object3D) => {
    for (const child of object.children) {
      if (child.userData['apart'] === true) {
        apart.push(child)
        continue
      }
      collect(child)
      if (!(child instanceof Mesh) || child instanceof InstancedMesh) continue
      const paint = paintOf(child.name)
      if (!paint || child.children.length > 0) continue
      const key = `${paint.into} ${String(child.castShadow)} ${String(child.receiveShadow)}`
      const found = alike.get(key) ?? { into: paint.into, meshes: [] }
      found.meshes.push(child as Mesh)
      alike.set(key, found)
    }
  }
  collect(thing)
  for (const { into, meshes } of alike.values()) {
    if (meshes.length > 1) replace(thing, meshes, into, materials)
  }
  for (const it of apart) mergePaint(it, materials)
}

function replace(
  thing: Object3D,
  meshes: readonly Mesh[],
  into: Merged,
  materials: Materials,
): void {
  const [first] = meshes
  if (!first) return
  const toThing = new Matrix4().copy(thing.matrixWorld).invert()
  const shapes = meshes.map((mesh) =>
    paintedShape(mesh).applyMatrix4(new Matrix4().multiplyMatrices(toThing, mesh.matrixWorld)),
  )
  const mesh = new Mesh(mergeGeometries(shapes), materials[into])
  mesh.name = into
  mesh.castShadow = first.castShadow
  mesh.receiveShadow = first.receiveShadow
  for (const it of meshes) {
    it.geometry.dispose()
    it.removeFromParent()
  }
  thing.add(mesh)
}

/** The shape of a mesh, where each corner knows which paint is on it. */
const paintedShape = ({ name, geometry }: Mesh): BufferGeometry => withPaint(geometry, name)

function withPaint(geometry: BufferGeometry, name: string): BufferGeometry {
  const { count } = geometry.getAttribute('position')
  const paint = new Float32Array(count).fill(paintOf(name)?.index ?? 0)
  return geometry.setAttribute('paint', new BufferAttribute(paint, 1))
}

/** Many meshes that stand still, and one that looks like all of them together. */
export interface Joined {
  readonly one: Mesh
  readonly parts: readonly Mesh[]
}

/** About the height of a storey, in metres. What is together should also be out of the picture together. */
const STOREY = 3.6

/**
 * Makes a few meshes that look like everything in plain colours in `things`, for a picture in which
 * nothing of it has to fade or move by itself: see `Fades.join`. What `keepApart` has marked is not in
 * it. Nothing is taken away from the things. They must be in place, as `mergePaint` leaves them.
 */
export function joinPaint(things: readonly Object3D[], materials: Materials): Joined[] {
  const alike = new Map<string, { into: Merged; parts: Mesh[] }>()
  const collect = (object: Object3D, height: number) => {
    if (object.userData['apart'] === true || !object.visible) return
    if (object instanceof Mesh && !(object instanceof InstancedMesh)) {
      const mesh = object as Mesh
      const into = isMerged(mesh.name) ? mesh.name : paintOf(mesh.name)?.into
      if (into) {
        const key = [into, height, mesh.castShadow, mesh.receiveShadow].join(' ')
        const found = alike.get(key) ?? { into, parts: [] }
        found.parts.push(mesh)
        alike.set(key, found)
      }
    }
    for (const child of object.children) collect(child, height)
  }
  for (const thing of things) {
    thing.updateWorldMatrix(true, true)
    collect(thing, Math.floor(middleOf(thing) / STOREY))
  }
  return [...alike.values()]
    .filter(({ parts }) => parts.length > 1)
    .map(({ into, parts }) => {
      const shapes = parts.map((mesh) => {
        const { name, matrixWorld, geometry } = mesh
        const shape = geometry.clone().applyMatrix4(matrixWorld)
        shape.deleteAttribute('uv')
        return isMerged(name) ? shape : withPaint(shape, name)
      })
      const one = new Mesh(mergeGeometries(shapes), materials[into])
      for (const shape of shapes) shape.dispose()
      one.name = into
      // It never fades itself, nobody can click on it, and nothing is in the picture twice.
      one.userData['twin'] = true
      one.raycast = () => undefined
      one.visible = false
      one.castShadow = parts[0]?.castShadow ?? false
      one.receiveShadow = parts[0]?.receiveShadow ?? false
      return { one, parts }
    })
}

const isMerged = (name: string): name is Merged => name === 'painted' || name === 'paintedCut'

/** The height of the middle of a thing. */
function middleOf(thing: Object3D): number {
  return new Box3().setFromObject(thing).getCenter(new Vector3()).y
}

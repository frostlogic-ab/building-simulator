import {
  BufferAttribute,
  type BufferGeometry,
  InstancedMesh,
  Matrix4,
  Mesh,
  type Object3D,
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
function paintedShape({ name, geometry }: Mesh): BufferGeometry {
  const { count } = geometry.getAttribute('position')
  const paint = new Float32Array(count).fill(paintOf(name)?.index ?? 0)
  return geometry.setAttribute('paint', new BufferAttribute(paint, 1))
}

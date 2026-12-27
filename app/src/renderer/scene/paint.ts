import {
  BufferAttribute,
  type BufferGeometry,
  type Group,
  InstancedMesh,
  Mesh,
  type Object3D,
} from 'three/webgpu'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { type MaterialName, type Materials, paintOf } from './materials'

/** The materials that several paints can share. */
type Merged = Extract<MaterialName, 'painted' | 'paintedCut'>

/**
 * Merges meshes that lie beside each other in a group and differ only in their colour and how they
 * shine. Each mesh costs time in every frame, whatever its size, and a machine is made of about ten
 * materials. It looks the same as before. What moves or fades by itself is in a group of its own,
 * and stays there.
 */
export function mergePaint(object: Object3D, materials: Materials): void {
  const groups: Object3D[] = []
  object.traverse((it) => {
    if (it.children.length > 1) groups.push(it)
  })
  for (const group of groups) {
    const alike = new Map<string, { into: Merged; meshes: Mesh[] }>()
    for (const child of group.children) {
      if (!(child instanceof Mesh) || child instanceof InstancedMesh) continue
      const paint = paintOf(child.name)
      if (!paint || child.children.length > 0) continue
      const key = `${paint.into} ${String(child.castShadow)} ${String(child.receiveShadow)}`
      const found = alike.get(key) ?? { into: paint.into, meshes: [] }
      found.meshes.push(child as Mesh)
      alike.set(key, found)
    }
    for (const { into, meshes } of alike.values()) {
      if (meshes.length > 1) replace(group as Group, meshes, into, materials)
    }
  }
}

function replace(group: Group, meshes: readonly Mesh[], into: Merged, materials: Materials): void {
  const [first] = meshes
  if (!first) return
  const mesh = new Mesh(mergeGeometries(meshes.map(paintedShape)), materials[into])
  mesh.name = into
  mesh.castShadow = first.castShadow
  mesh.receiveShadow = first.receiveShadow
  for (const { geometry } of meshes) geometry.dispose()
  group.remove(...meshes)
  group.add(mesh)
}

/** The shape of a mesh, where each corner knows which paint is on it. */
function paintedShape({ name, geometry }: Mesh): BufferGeometry {
  const { count } = geometry.getAttribute('position')
  const paint = new Float32Array(count).fill(paintOf(name)?.index ?? 0)
  return geometry.setAttribute('paint', new BufferAttribute(paint, 1))
}

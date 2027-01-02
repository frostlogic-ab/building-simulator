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
import { mergeShapes } from './details'
import { type MaterialName, type Materials, paintOf } from './materials'

/** The materials that several paints can share. */
type Merged = Extract<MaterialName, 'painted' | 'paintedCut'>

/** What `Fades` has to know of a mesh. Only those with the same flags are merged. */
const FLAGS = ['edgeless', 'seenFromAfar'] as const

/** Keeps a group whole in `mergePaint`, because it moves, fades or disappears by itself. */
export function keepApart(group: Object3D): void {
  group.userData['apart'] = true
}

/**
 * The same for a group that fades by itself but never moves. From afar it is drawn together with the fixed
 * parts of other things: see `joinPaint`.
 */
export function keepFading(group: Object3D): void {
  keepApart(group)
  group.userData['still'] = true
}

/**
 * Says that nothing in the group moves by itself, so that nobody has to work out in every frame where
 * it is. Neither it nor what it stands in may move after it was drawn first, and nothing be added to it.
 */
export function keepStill(group: Object3D): void {
  group.traverse((object) => {
    object.updateMatrix()
    object.matrixAutoUpdate = false
  })
  const update = group.updateMatrixWorld.bind(group)
  let isDone = false
  group.updateMatrixWorld = (force) => {
    if (isDone) return
    isDone = true
    update(force)
  }
}

/**
 * Merges the meshes of one thing that differ only in their colour and how they shine, also those in
 * different groups of it. Each mesh costs time in every frame, whatever its size, and a machine is made
 * of many parts in about ten materials. It looks the same as before. What `keepApart` has marked is
 * merged by itself. Its place in the thing must not change before this. Meshes that are drawn at many
 * places are merged when they share those, as all of one piece of furniture do.
 */
export function mergePaint(thing: Object3D, materials: Materials): void {
  thing.updateWorldMatrix(true, true)
  const alike = new Map<string, { into: Merged; meshes: Mesh[] }>()
  const places: unknown[] = []
  const apart: Object3D[] = []
  const collect = (object: Object3D) => {
    for (const child of object.children) {
      if (child.userData['apart'] === true) {
        apart.push(child)
        continue
      }
      collect(child)
      if (!(child instanceof Mesh)) continue
      const paint = paintOf(child.name)
      if (!paint || child.children.length > 0) continue
      const where = child instanceof InstancedMesh ? child.instanceMatrix : null
      if (!places.includes(where)) places.push(where)
      const { castShadow, receiveShadow } = child
      const flags = FLAGS.filter((flag) => child.userData[flag] === true)
      const key = [paint.into, castShadow, receiveShadow, ...flags, places.indexOf(where)].join(' ')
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
  const isRepeated = first instanceof InstancedMesh
  const toThing = new Matrix4().copy(thing.matrixWorld).invert()
  const shapes = meshes.map((mesh) =>
    // What is repeated stands around its own middle, and not around that of the thing.
    isRepeated
      ? paintedShape(mesh)
      : paintedShape(mesh).applyMatrix4(new Matrix4().multiplyMatrices(toThing, mesh.matrixWorld)),
  )
  const merged = mergeShapes(shapes)
  const mesh = isRepeated
    ? new InstancedMesh(merged, materials[into], first.count)
    : new Mesh(merged, materials[into])
  if (isRepeated && mesh instanceof InstancedMesh) mesh.instanceMatrix = first.instanceMatrix
  mesh.name = into
  mesh.castShadow = first.castShadow
  mesh.receiveShadow = first.receiveShadow
  for (const flag of FLAGS) if (first.userData[flag] === true) mesh.userData[flag] = true
  const parent = isRepeated ? first.parent : thing
  for (const it of meshes) {
    it.geometry.dispose()
    it.removeFromParent()
  }
  parent?.add(mesh)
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
    const { apart, still } = object.userData
    if ((apart === true && still !== true) || !object.visible) return
    // What hangs on a mesh would disappear with it.
    const isAlone = object.children.length === 0
    if (object instanceof Mesh && !(object instanceof InstancedMesh) && isAlone) {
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
      for (const part of parts) keepStill(part)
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

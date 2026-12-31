import {
  BufferAttribute,
  BufferGeometry,
  type EdgesGeometry,
  LineSegments,
  type Material,
  Mesh,
  type Object3D,
  Vector3,
} from 'three/webgpu'
import { Chosen, isSame } from './chosen'
import { countOf, detailsOf } from './details'

/** Things on this layer are not in the picture, but still cast their shadow. */
export const SHADOW_ONLY = 1

/**
 * Draws many meshes that stand still in one go, some of them solid and others as glass with bright
 * edges. Each mesh costs time in every frame, whatever its size. The corners of all of them stay on the
 * graphics card, and only the list of those to draw changes: first what is solid, then what is glass.
 */
export class Together {
  /** The shadow of what is glass. */
  private readonly shade: Mesh
  private readonly glass: Mesh
  private readonly outline: LineSegments
  private readonly faces: Chosen
  private readonly lines: Chosen
  private solids: readonly number[] = []
  /** The pieces of what is solid: see `facesOf`. */
  private drawn: readonly number[] = []
  private glasses: readonly number[] = []

  /**
   * `one` looks like all of `meshes` together, with their shapes in the same order. `edges` has the
   * bright edges of each of them.
   */
  constructor(
    private readonly one: Mesh,
    meshes: readonly Mesh[],
    edges: readonly (EdgesGeometry | null)[],
    materials: { glass: Material; outline: Material },
  ) {
    const { geometry } = one
    this.faces = facesOf(geometry, meshes)
    geometry.setIndex(this.faces.attribute)
    geometry.computeBoundingSphere()
    const same = new BufferGeometry().setIndex(this.faces.attribute)
    for (const [name, attribute] of Object.entries(geometry.attributes)) {
      same.setAttribute(name, attribute)
    }
    same.boundingSphere = geometry.boundingSphere
    this.glass = new Mesh(same, materials.glass)
    this.shade = new Mesh(same, one.material)
    this.shade.name = one.name
    this.shade.castShadow = one.castShadow
    this.shade.receiveShadow = one.receiveShadow

    const lines = new BufferGeometry()
    const corners = cornersOf(meshes, edges)
    lines.setAttribute('position', new BufferAttribute(corners, 3))
    lines.boundingSphere = geometry.boundingSphere
    this.lines = new Chosen(
      BufferAttribute,
      Uint32Array.from({ length: corners.length / 3 }, (_, i) => i),
      edges.map((it) => it?.getAttribute('position').count ?? 0),
    )
    lines.setIndex(this.lines.attribute)
    this.outline = new LineSegments(lines, materials.outline)

    for (const it of [this.glass, this.outline]) {
      it.renderOrder = 1
      it.userData['fade'] = 1
    }
    for (const it of this.added) {
      it.userData['twin'] = true
      it.raycast = () => undefined
      it.matrixAutoUpdate = false
    }
    geometry.setDrawRange(0, 0)
    same.setDrawRange(0, 0)
    lines.setDrawRange(0, 0)
    this.show()
  }

  /** What has to be on the stage beside `one`. */
  get added(): Object3D[] {
    return [this.shade, this.glass, this.outline]
  }

  /** How much of the glass is left out, from 0 to 1. */
  set faint(amount: number) {
    for (const it of [this.glass, this.outline]) it.userData['faint'] = amount
  }

  /**
   * Draws the meshes with these numbers, and no others. The small details are left out of those that
   * `lacksDetails`, except the edges of glass, which are as wide from everywhere.
   */
  draw(
    solids: readonly number[],
    glasses: readonly number[],
    lacksDetails: (mesh: number) => boolean,
  ): void {
    const { faces, lines, one, glass, outline } = this
    const piecesOf = (meshes: readonly number[]) =>
      meshes.flatMap((it) => (lacksDetails(it) ? [2 * it] : [2 * it, 2 * it + 1]))
    const solid = piecesOf(solids)
    const hasSameSolids = isSame(solid, this.drawn)
    const start = hasSameSolids ? one.geometry.drawRange.count : faces.put(solid)
    this.drawn = solid
    one.geometry.setDrawRange(0, start)
    glass.geometry.setDrawRange(start, faces.put(piecesOf(glasses), start) - start)
    if (!isSame(glasses, this.glasses)) outline.geometry.setDrawRange(0, lines.put(glasses))
    ;[this.solids, this.glasses] = [solids, glasses]
    this.show()
  }

  /** Puts in the picture what `draw` has said. */
  show(): void {
    this.one.visible = this.solids.length > 0
    for (const it of this.added) it.visible = this.glasses.length > 0
    this.shade.layers.set(SHADOW_ONLY)
  }

  /** The same, but with what is glass as solid as the rest. */
  showSolid(): void {
    this.show()
    this.glass.visible = false
    this.outline.visible = false
    this.shade.layers.set(0)
  }

  /** Puts everything in the picture, so that its shaders are made. */
  showAll(): void {
    this.one.visible = true
    for (const it of this.added) it.visible = true
  }

  dispose(): void {
    for (const it of this.added) it.removeFromParent()
    this.glass.geometry.dispose()
    this.outline.geometry.dispose()
  }
}

/** Two pieces of each mesh, one after another: all but its details, and its details. */
function facesOf({ index }: BufferGeometry, meshes: readonly Mesh[]): Chosen {
  const all: number[] = []
  const counts: number[] = []
  let begin = 0
  for (const { geometry } of meshes) {
    const count = countOf(geometry)
    const corners = Array.from({ length: count }, (_, i) => index?.getX(begin + i) ?? begin + i)
    const isDetail = new Uint8Array(count)
    for (const [start, length] of detailsOf(geometry)?.pieces ?? []) {
      isDetail.fill(1, start, start + length)
    }
    for (const which of [0, 1]) {
      const own = corners.filter((_, i) => isDetail[i] === which)
      for (const it of own) all.push(it)
      counts.push(own.length)
    }
    begin += count
  }
  return new Chosen(BufferAttribute, Uint32Array.from(all), counts)
}

/** Both ends of all bright edges, where the meshes stand. */
function cornersOf(
  meshes: readonly Mesh[],
  edges: readonly (EdgesGeometry | null)[],
): Float32Array {
  const count = edges.reduce((sum, it) => sum + (it?.getAttribute('position').count ?? 0), 0)
  const corners = new Float32Array(count * 3)
  const at = new Vector3()
  let end = 0
  edges.forEach((its, i) => {
    const [mesh, position] = [meshes[i], its?.getAttribute('position')]
    if (!mesh || !position) return
    mesh.updateWorldMatrix(true, false)
    for (let corner = 0; corner < position.count; corner++) {
      at.fromBufferAttribute(position, corner).applyMatrix4(mesh.matrixWorld).toArray(corners, end)
      end += 3
    }
  })
  return corners
}

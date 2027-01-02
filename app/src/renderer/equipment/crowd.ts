import {
  type BufferGeometry,
  Group,
  InstancedBufferAttribute,
  InstancedMesh,
  Matrix4,
  Mesh,
  type Object3D,
} from 'three/webgpu'
import type { Materials, Warmth } from '../scene/materials'

/** A part of equipment that is there many times, and that can be drawn together with those of others. */
export interface FromAfar {
  /** What the equipment draws itself. It has nothing but meshes that are drawn at many places. */
  readonly own: Object3D
  /** Whether it looks the same when it is drawn together with others now. */
  canJoin(): boolean
  /** For goods: the colour of their temperature, and how much the lights of their cabinet are on. */
  readonly look?: { readonly warmth: Warmth; light(): number }
}

/** The places of one mesh in the mesh that stands for many. */
interface Places {
  readonly of: InstancedMesh
  readonly first: number
  readonly into: InstancedMesh
}

interface Member {
  readonly part: FromAfar
  readonly places: readonly Places[]
  isJoined: boolean
  /** What was drawn last. */
  drawn: string
}

/** So many pictures are drawn with everything by itself, so that the shaders of all of it are made. */
const FIRST = 3

const NOWHERE = new Matrix4().makeScale(0, 0, 0)

/**
 * Draws the goods and the doors of many cabinets with a few meshes, as long as the camera is far away from them
 * and they do not fade. Each mesh costs time in every picture, and a supermarket has forty cabinets. They
 * still show what the core has calculated for each of them.
 */
export class Crowd {
  readonly object = new Group()
  private readonly members: Member[]
  private pictures = 0

  /** `parts` must be in their places in `parent`, in which the object of this will stand. */
  constructor(
    parts: readonly FromAfar[],
    private readonly parent: Object3D,
    materials: Materials,
  ) {
    this.object.name = 'crowd'
    const alike = new Map<string, { part: FromAfar; mesh: InstancedMesh }[]>()
    for (const part of parts) {
      for (const mesh of repeatedIn(part.own)) {
        const key = `${mesh.name} ${shapeOf(mesh.geometry)}`
        alike.set(key, [...(alike.get(key) ?? []), { part, mesh }])
      }
    }
    const places = new Map<FromAfar, Places[]>(parts.map((part) => [part, []]))
    for (const those of alike.values()) {
      const into = meshFor(
        those.map(({ mesh }) => mesh),
        those.some(({ part }) => part.look !== undefined),
        materials,
      )
      if (!into) continue
      let first = 0
      for (const { part, mesh } of those) {
        places.get(part)?.push({ of: mesh, first, into })
        first += mesh.count
      }
      this.object.add(into)
    }
    this.members = parts.map((part) => ({
      part,
      places: places.get(part) ?? [],
      isJoined: false,
      drawn: '',
    }))
  }

  /** Call it before each picture, when all equipment is as it should be. */
  update(): void {
    if (this.pictures < FIRST) {
      this.pictures++
      return
    }
    for (const member of this.members) {
      const { part, places } = member
      const isJoined = part.canJoin() && places.every(({ of }) => isPlainlySeen(of))
      if (isJoined) this.draw(member)
      else if (member.isJoined) this.leave(member)
      member.isJoined = isJoined
      for (const { of } of places) of.visible = !isJoined
    }
  }

  private draw(member: Member): void {
    const { part, places } = member
    const { look } = part
    const light = look?.light() ?? 1
    const now = [
      ...places.map(({ of }) => of.instanceMatrix.version),
      ...(look
        ? [look.warmth.colour.getHex(), look.warmth.share.toFixed(3), light.toFixed(2)]
        : []),
    ].join(' ')
    if (member.isJoined && now === member.drawn) return
    member.drawn = now
    part.own.updateWorldMatrix(true, true)
    const toParent = new Matrix4().copy(this.parent.matrixWorld).invert()
    const [all, own] = [new Matrix4(), new Matrix4()]
    for (const { of, first, into } of places) {
      all.multiplyMatrices(toParent, of.matrixWorld)
      for (let i = 0; i < of.count; i++) {
        of.getMatrixAt(i, own)
        into.setMatrixAt(first + i, own.premultiply(all))
      }
      into.instanceMatrix.needsUpdate = true
      if (!look) continue
      const [warmth, lit] = [
        into.geometry.getAttribute('warmth'),
        into.geometry.getAttribute('lit'),
      ]
      const { colour, share } = look.warmth
      for (let i = first; i < first + of.count; i++) {
        warmth.setXYZW(i, colour.r, colour.g, colour.b, share)
        lit.setX(i, light)
      }
      warmth.needsUpdate = true
      lit.needsUpdate = true
    }
  }

  private leave({ places }: Member): void {
    for (const { of, first, into } of places) {
      for (let i = 0; i < of.count; i++) into.setMatrixAt(first + i, NOWHERE)
      into.instanceMatrix.needsUpdate = true
    }
  }
}

function repeatedIn(object: Object3D): InstancedMesh[] {
  const found: InstancedMesh[] = []
  object.traverse((child) => {
    // Clear glass is not seen from afar.
    if (child instanceof InstancedMesh && child.name !== 'caseGlass' && !child.userData['twin'])
      found.push(child as InstancedMesh)
  })
  return found
}

/** Whether nothing fades, hides or dims it. */
const isPlainlySeen = ({ userData, layers }: Mesh): boolean =>
  !userData['fade'] && !userData['dim'] && layers.isEnabled(0)

/** The same text for the same shape in the same colours. */
function shapeOf({ attributes }: BufferGeometry): string {
  return ['position', 'paint']
    .map((name) => {
      const values = attributes[name]?.array ?? []
      let sum = 7
      for (const value of values) sum = (sum * 31 + Math.round(value * 1e4) + 1e6) % 2147483647
      return `${String(values.length)} ${String(sum)}`
    })
    .join(' ')
}

/** One mesh for the places of all these. None of them is shown yet. */
function meshFor(
  meshes: readonly InstancedMesh[],
  isGoods: boolean,
  materials: Materials,
): InstancedMesh | undefined {
  const [one] = meshes
  if (!one) return undefined
  const all = meshes.reduce((sum, { count }) => sum + count, 0)
  const shape = one.geometry.clone()
  if (isGoods) {
    const tints = meshes.flatMap(({ geometry }) => [...geometry.getAttribute('tint').array])
    shape.setAttribute('tint', new InstancedBufferAttribute(new Float32Array(tints), 3))
    shape.setAttribute('warmth', new InstancedBufferAttribute(new Float32Array(all * 4), 4))
    shape.setAttribute('lit', new InstancedBufferAttribute(new Float32Array(all), 1))
  }
  const into = new InstancedMesh(shape, isGoods ? materials.goodsFromAfar : one.material, all)
  for (let i = 0; i < all; i++) into.setMatrixAt(i, NOWHERE)
  into.name = one.name
  into.receiveShadow = one.receiveShadow
  into.castShadow = false
  into.frustumCulled = false
  // It never fades itself, and nobody can click on it.
  into.userData['twin'] = true
  into.raycast = () => undefined
  return into
}

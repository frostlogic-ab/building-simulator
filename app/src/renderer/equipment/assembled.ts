import { Box3, Group, Vector3 } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { box, cylinder, Parts, type Point, roundedBox } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { type EquipmentModel, type PlacedPart, type Port, standInPlace } from './model'
import { isPart, partNamed } from './parts'
import type { Extent } from './parts/part'
import { ALONG_X } from './parts/shapes'
import { type EquipmentType, isMovedByHand, type Shape, sizesOf } from './type'

/** The posts at the corners, and the slab that they stand on, in metres. */
const [POST, SLAB] = [0.025, 0.03]
/** No part gets smaller than this, however close to the side it is put. */
const SMALLEST = 0.05

/** The shapes of a type that the app can draw. */
const drawable = ({ look }: EquipmentType): Shape[] =>
  look.shapes.filter(({ shape }) => isPart(shape))

export const canAssemble = (type: EquipmentType): boolean => drawable(type).length > 0

/** These shapes carry what is on them, or hang on a wall. All others need a rack around them. */
const STANDS_ALONE: ReadonlySet<string> = new Set([
  'casing',
  'ceiling-panel',
  'control-cabinet',
  'frame',
  'mast',
  'radiator',
  'server-rack',
  'wall-unit',
])
/** This one hangs on a wall too when there is nothing else. */
const CONTROLLER = 'controller-box'

const needsRack = (parts: readonly Shape[]): boolean =>
  parts.some(({ shape }) => shape !== CONTROLLER) &&
  !parts.some(({ shape }) => STANDS_ALONE.has(shape))

/** A part in its place, with where pipes join it in the coordinates of the equipment. */
export interface JoinedPart extends PlacedPart {
  joints: Readonly<Partial<Record<string, Point>>>
}

/**
 * Makes the parts that `look` in an equipment.json names, and puts them into `object`. Each part is
 * where it is put, and as large as it can be without leaving the size that is given there. With
 * `onPipes`, a part that pipes join has the middle of its pipe in its place, so that pipes between
 * parts are straight.
 */
export function placeParts(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
  object: Group,
  onPipes = false,
): JoinedPart[] {
  const { width_m: width, height_m: height, depth_m: depth } = type.look.size
  return drawable(type).map((shape): JoinedPart => {
    const { x_m: x, y_m: y, z_m: z } = shape.position
    const between = (at: number, from: number, to: number) =>
      Math.max(SMALLEST, 2 * Math.min(at - from, to - at))
    const room: Extent = {
      length: between(x, -width / 2, width / 2),
      height: between(z, 0, height),
      width: between(y, -depth / 2, depth / 2),
    }
    const body = type.body.find(({ id }) => id === shape.part)
    const request = {
      sizes: body ? sizesOf(body, equipment) : {},
      room,
      flow: 1,
      byHand: isMovedByHand(type, shape.part),
      doors: [],
    } as const
    const made = partNamed(shape.shape)(request, materials)
    // A pump, for example, is as large as its flow asks for. Its middle is not always at zero.
    const around = new Box3().setFromObject(made.object)
    const size = around.getSize(new Vector3())
    const scale = Math.min(1, room.length / size.x, room.height / size.y, room.width / size.z)
    const isOnPipe = onPipes && Object.keys(made.ports).length > 0
    const middle = isOnPipe ? new Vector3() : around.getCenter(new Vector3()).multiplyScalar(scale)
    // The parts of a group keep their own places, so they are moved together.
    const part = new Group().add(made.object)
    part.name = `${shape.shape}${shape.part ? ` ${shape.part}` : ''}`
    part.scale.setScalar(scale)
    part.position.set(x, z, -y).sub(middle)
    object.add(part)
    const joints = Object.entries(made.ports).map(([joint, at]): [string, Point] => [
      joint,
      new Vector3(...at).multiplyScalar(scale).add(part.position).toArray(),
    ])
    return {
      ...shape,
      joints: Object.fromEntries(joints),
      made: {
        ...made,
        object: part,
        get seen() {
          return made.seen
        },
      },
    }
  })
}

/**
 * Equipment that is put together from the 3D parts in its equipment.json, in an open rack if nothing
 * else carries them.
 */
export function createAssembled(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const { width_m: width, height_m: height, depth_m: depth } = type.look.size
  const object = new Group()
  const placed = placeParts(equipment, type, materials, object)
  const still = new Parts()
  if (needsRack(placed)) {
    still.add('frame', roundedBox(width, SLAB, depth, 0.004), [0, SLAB / 2, 0])
    for (const x of [-1, 1]) {
      for (const z of [-1, 1]) {
        const at = [(x * (width - POST)) / 2, height / 2, (z * (depth - POST)) / 2] as const
        still.add('galvanised', box(POST, height, POST), at)
      }
      const rail = [(x * (width - POST)) / 2, height - POST / 2, 0] as const
      still.add('galvanised', box(POST, POST, depth), rail)
    }
    for (const z of [-1, 1]) {
      const rail = [0, height - POST / 2, (z * (depth - POST)) / 2] as const
      still.add('galvanised', box(width, POST, POST), rail)
    }
  }
  const ports = addPorts(type, still)
  object.add(still.build(materials))
  return standInPlace(equipment, type, object, placed, ports)
}

/** Pipes leave through the top, and air enters on the left and leaves on the right. */
export function addPorts(
  { connections, look: { size } }: Pick<EquipmentType, 'connections' | 'look'>,
  still: Parts,
): Record<string, Port> {
  const { width_m: w, height_m: h, depth_m: d } = size
  const water = connections.filter(({ medium }) => medium === 'water')
  const ports = water.map(({ id }, i): [string, Port] => {
    const x = ((i + 0.5) / water.length - 0.5) * w * 0.8
    still.add('brass', cylinder(0.017, 0.02, 6), [x, h, 0])
    return [id, { at: [x, h, 0], towards: [0, 1, 0] }]
  })
  for (const side of [-1, 1] as const) {
    const air = connections.filter(
      ({ medium, direction }) => medium === 'air' && (direction === 'out' ? 1 : -1) === side,
    )
    air.forEach(({ id }, i) => {
      const y = h * (1 - (i + 0.5) / air.length)
      const radius = Math.min(d, h / air.length) * 0.35
      still.add('black', cylinder(radius, 0.01, 32), [(side * w) / 2, y, 0], ALONG_X)
      ports.push([id, { at: [(side * w) / 2, y, 0], towards: [side, 0, 0] }])
    })
  }
  return Object.fromEntries(ports)
}

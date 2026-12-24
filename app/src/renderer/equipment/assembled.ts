import { Box3, Group, Vector3 } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { box, cylinder, Parts, roundedBox } from '../scene/geometry'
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

/**
 * Equipment that is put together from the 3D parts that `look` in its equipment.json names, in an
 * open frame of the size that is given there. Each part is where it is put, and as large as it can be
 * without leaving the frame.
 */
export function createAssembled(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const { width_m: width, height_m: height, depth_m: depth } = type.look.size
  const shapes = drawable(type)
  const object = new Group()
  const placed = shapes.map((shape): PlacedPart => {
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
    const middle = around.getCenter(new Vector3()).multiplyScalar(scale)
    // The parts of a group keep their own places, so they are moved together.
    const part = new Group().add(made.object)
    part.name = `${shape.shape}${shape.part ? ` ${shape.part}` : ''}`
    part.scale.setScalar(scale)
    part.position.set(x, z, -y).sub(middle)
    object.add(part)
    return {
      ...shape,
      made: {
        ...made,
        object: part,
        get seen() {
          return made.seen
        },
      },
    }
  })

  const still = new Parts()
  if (!shapes.some(({ shape }) => shape === 'casing')) {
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
  { connections, look: { size } }: EquipmentType,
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

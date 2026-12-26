import { Group } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import type { Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { type EquipmentModel, type Port, standInPlace, type Way } from './model'
import { partNamed } from './parts'
import { damperRadius, HALF } from './parts/duct-damper'
import { type EquipmentType, sizesOf } from './type'

const SHAPE = 'duct-damper'

/** Whether it is a damper in a duct, and nothing else. */
export const isDuctDamper = ({ look: { shapes }, body }: EquipmentType): boolean =>
  shapes.length === 1 && shapes[0]?.shape === SHAPE && body[0]?.id === shapes[0].part

/**
 * A damper in the duct of a room. The air passes it from the left to the right. `duct` is the diameter
 * of the ducts that it is in, in mm.
 */
export function createDuctDamper(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
  duct?: number,
): EquipmentModel {
  const [shape] = type.look.shapes
  const [body] = type.body
  if (!shape || !body) throw new Error('A duct damper needs one part')
  const { width_m: length, height_m: height, depth_m: width } = type.look.size
  const sizes = sizesOf(body, equipment)
  if (duct !== undefined) sizes['duct-diameter'] = duct
  const made = partNamed(SHAPE)(
    { sizes, room: { length, height, width }, flow: 1, byHand: false, doors: [] },
    materials,
  )
  const up = shape.position.z_m
  made.object.position.y = up

  const [start, end]: [Point, Point] = [
    [-HALF, up, 0],
    [HALF, up, 0],
  ]
  const ports: Record<string, Port> = {}
  const ways: Record<string, Way> = {}
  for (const [path, passed] of Object.entries(body.paths)) {
    if (!passed) continue
    ports[passed.from] = { at: start, towards: [-1, 0, 0] }
    ports[passed.to] = { at: end, towards: [1, 0, 0] }
    ways[`${body.id}/${path}`] = {
      medium: 'air',
      route: [start, end],
      radius: damperRadius(sizes['air-flow'] ?? 100, sizes['velocity'] ?? 5),
      bend: 0,
      isOpen: false,
    }
  }
  return standInPlace(
    equipment,
    type,
    new Group().add(made.object),
    [{ ...shape, made }],
    ports,
    ways,
  )
}

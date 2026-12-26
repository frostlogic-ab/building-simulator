import { Group, Matrix4, Quaternion, Vector3 } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { addPipe, bendOf } from '../building/routes'
import { box, cylinder, Parts, type Point, roundedBox, torus } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import type { InGround } from './district-heating'
import { type EquipmentModel, type Port, standInPlace } from './model'
import type { EquipmentType } from './type'

/** The radius of the pipe in the ground, and how far before its end the stopcock is. */
const [IN_GROUND, STOPCOCK] = [0.025, 0.1]

/** Whether it is the pipe that cold water comes from, which is outside of the building. */
export const isWaterMain = ({ body }: EquipmentType): boolean =>
  body.length === 1 && body[0]?.type === 'water-main'

/**
 * Where the water from the street enters the building: one pipe from the ground, with the stopcock
 * of the water company on it. `inGround` tells its way from far away. Without it, only what is in
 * the building is there.
 */
export function createWaterMain(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
  inGround?: InGround,
): EquipmentModel {
  const { width_m: width, height_m: height, depth_m: depth } = type.look.size
  const [body] = type.body
  const [path, ends] = Object.entries(body?.paths ?? {})[0] ?? []
  const still = new Parts()
  // The plate that carries it
  still.add('galvanised', roundedBox(width * 0.7, height, 0.012, 0.004), [
    0,
    height / 2,
    -depth / 2,
  ])
  const end: Point = [0, height, 0]
  const ports: Record<string, Port> = { [ends?.to ?? '']: { at: end, towards: [0, 1, 0] } }

  const { position, rotation_deg: turned } = equipment
  const toStage = new Matrix4()
    .makeRotationY((turned * Math.PI) / 180)
    .setPosition(position.x_m, position.z_m, -position.y_m)
  const toLocal = toStage.clone().invert()
  const moved = (at: Point, matrix: Matrix4): Point =>
    new Vector3(...at).applyMatrix4(matrix).toArray()
  const route = inGround?.(moved(end, toStage), 0) ?? []
  const local = route.map((at) => moved(at, toLocal))

  // It comes from below, or level where the floor is far below the ground.
  const from = new Vector3(...(local.at(-2) ?? [0, 0, 0])).sub(new Vector3(...end)).normalize()
  const at = new Vector3(...end).addScaledVector(from, STOPCOCK)
  addStopcock(still, at, from)
  still.add('galvanised', box(0.03, 0.02, depth / 2), [0, at.y - IN_GROUND, -depth / 4])
  const object = still.build(materials)
  const model = standInPlace(equipment, type, object, [], ports)
  if (!body || path === undefined || route.length < 2) return model

  // The pipe in the ground does not belong to the space that it takes in the building.
  const ground = new Parts()
  addPipe(ground, local, IN_GROUND, 'blue')
  const pipes = new Group().add(ground.build(materials))
  pipes.name = 'in the ground'
  object.add(pipes)
  return {
    ...model,
    ways: {
      [`${body.id}/${path}`]: {
        medium: 'water',
        route,
        radius: IN_GROUND,
        bend: bendOf(IN_GROUND),
        isOpen: false,
      },
    },
  }
}

/** A valve with a round blue handle on a pipe that goes along `axis`. */
function addStopcock(parts: Parts, at: Vector3, axis: Vector3): void {
  const turn = new Quaternion().setFromUnitVectors(new Vector3(0, 1, 0), axis)
  // The handle looks up from a level pipe, and to the front from one that goes up.
  const isLevel = Math.abs(axis.y) < 0.5
  const out = isLevel ? new Vector3(0, 1, 0) : new Vector3(0, 0, 1)
  const lay = (shape: ReturnType<typeof cylinder>) => shape.applyQuaternion(turn)
  const place = (metres: number): Point => at.clone().addScaledVector(axis, metres).toArray()
  parts.add('brass', lay(cylinder(IN_GROUND * 1.5, 0.07, 28)), place(0))
  for (const side of [-1, 1]) {
    parts.add('brass', lay(cylinder(IN_GROUND * 1.75, 0.016, 6)), place(side * 0.035))
  }
  const facing = new Quaternion().setFromUnitVectors(new Vector3(0, 1, 0), out)
  const upon = (metres: number): Point => at.clone().addScaledVector(out, metres).toArray()
  parts.add('steel', cylinder(0.006, 0.05, 12).applyQuaternion(facing), upon(0.055))
  parts.add(
    'blue',
    torus(0.032, 0.005)
      .rotateX(Math.PI / 2)
      .applyQuaternion(facing),
    upon(0.08),
  )
  for (const angle of [0, Math.PI / 2]) {
    const spoke = box(0.064, 0.005, 0.007).rotateY(angle)
    parts.add('blue', spoke.applyQuaternion(facing), upon(0.08))
  }
}

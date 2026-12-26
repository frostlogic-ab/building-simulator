import { Group, Matrix4, Vector3 } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { addPipe, bendOf } from '../building/routes'
import {
  box,
  cylinder,
  Parts,
  pipe,
  type Point,
  roundCorners,
  roundedBox,
  sphere,
  torus,
} from '../scene/geometry'
import type { Materials } from '../scene/materials'
import type { InGround } from './district-heating'
import { type EquipmentModel, type Port, standInPlace } from './model'
import { ALONG_Z } from './parts/shapes'
import type { EquipmentType } from './type'

/** The radius of the pipe in the ground. */
const IN_GROUND = 0.02
/** How far from the middle it goes up, as a part of the width, and how high it comes in. */
const [RISER, LOW] = [0.36, 0.07]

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
  /** It goes up beside the pipe to the building, on the side that it comes from. */
  const inlet = (side: number): Point => [side * width * RISER, LOW, 0]
  const laid = (at: Point) => inGround?.(moved(at, toStage), 0) ?? []
  const comesFrom = moved(laid(inlet(-1)).at(-2) ?? [0, 0, 0], toLocal)
  const side = comesFrom[0] > width / 2 ? 1 : -1
  const riser = inlet(side)
  const bend = bendOf(IN_GROUND)
  const over = height - IN_GROUND
  const inside: readonly Point[] = [riser, [riser[0], over, 0], [0, over, 0], end]
  still.add('cutCopper', pipe(roundCorners(inside, bend), IN_GROUND, 0, 16))
  still.add('cutCopper', sphere(IN_GROUND, 12), riser)
  addStopcock(still, [riser[0], (LOW + over) / 2, 0])
  still.add('galvanised', box(0.03, 0.02, depth / 2), [riser[0], over - 0.06, -depth / 4])
  const object = still.build(materials)
  const model = standInPlace(equipment, type, object, [], ports)
  const route = laid(riser)
  if (!body || path === undefined || route.length < 2) return model

  // The pipe in the ground does not belong to the space that it takes in the building.
  const ground = new Parts()
  addPipe(
    ground,
    route.map((at) => moved(at, toLocal)),
    IN_GROUND,
    'blue',
  )
  const pipes = new Group().add(ground.build(materials))
  pipes.name = 'in the ground'
  object.add(pipes)
  // The street decides how warm it is, all the way.
  const piece = { radius: IN_GROUND, done: [1, 1], beside: 1 } as const
  return {
    ...model,
    ways: {
      [`${body.id}/${path}`]: {
        medium: 'water',
        route,
        radius: IN_GROUND,
        bend,
        isOpen: false,
        branches: [
          { ...piece, route },
          { ...piece, route: inside.map((at) => moved(at, toStage)) },
        ],
      },
    },
  }
}

/** A valve with a round blue handle to the front, on a pipe that goes up. */
function addStopcock(parts: Parts, [x, y, z]: Point): void {
  parts.add('brass', cylinder(IN_GROUND * 1.4, 0.07, 28), [x, y, z])
  for (const side of [-1, 1]) {
    parts.add('brass', cylinder(IN_GROUND * 1.65, 0.016, 6), [x, y + side * 0.035, z])
  }
  parts.add('steel', cylinder(0.006, 0.05, 12), [x, y, z + 0.055], ALONG_Z)
  parts.add('blue', torus(0.032, 0.005), [x, y, z + 0.08])
  for (const angle of [0, Math.PI / 2]) {
    parts.add('blue', box(0.064, 0.007, 0.005), [x, y, z + 0.08], [0, 0, angle])
  }
}

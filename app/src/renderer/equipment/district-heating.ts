import { Group, Matrix4, Vector3 } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { addPipe, bendOf } from '../building/routes'
import { box, cylinder, Parts, type Point, roundedBox } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { type EquipmentModel, type Port, standInPlace } from './model'
import type { EquipmentType } from './type'

/** The way of a pipe in the ground to a place on the stage, so many metres under the upper one. */
export type InGround = (end: Point, under: number) => readonly Point[]

/** The radius of the steel pipes in the ground. A joint in the building has one like that inside. */
const [IN_GROUND, JOINT] = [0.035, 0.0125]

/** Whether it is the network that heat comes from, which is outside of the building. */
export const isDistrictHeating = ({ body }: EquipmentType): boolean =>
  body.length === 1 && body[0]?.type === 'district-heating'

/**
 * Where the district heating enters the building: two pipes from the ground, the hot supply above
 * the return, with a valve on each. `inGround` tells their way from far away. Without it, only what
 * is in the building is there.
 */
export function createDistrictHeating(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
  inGround?: InGround,
): EquipmentModel {
  const { width_m: width, height_m: height, depth_m: depth } = type.look.size
  const [body] = type.body
  const [path, ends] = Object.entries(body?.paths ?? {})[0] ?? []
  const still = new Parts()
  // The plate on the wall that carries both
  still.add('galvanised', roundedBox(width * 0.5, height, 0.012, 0.004), [
    0,
    height / 2,
    -depth / 2,
  ])
  const heights = { [ends?.to ?? '']: height * 0.75, [ends?.from ?? '']: height * 0.25 }
  const ports: Record<string, Port> = {}
  const inlets: Record<string, Point> = {}
  for (const [id, up] of Object.entries(heights)) {
    const colour = id === ends?.to ? 'red' : 'blue'
    still.add('galvanised', box(0.03, 0.02, depth / 2), [0, up - IN_GROUND, -depth / 4])
    still.add('black', cylinder(IN_GROUND, width * 0.55, 28), [-width * 0.1, up, 0], ALONG_X)
    for (const x of [-0.375, 0.175]) {
      still.add('steel', cylinder(IN_GROUND * 1.7, 0.012, 32), [x * width, up, 0], ALONG_X)
    }
    // A ball valve that only the network company turns
    still.add('steel', cylinder(IN_GROUND * 1.15, 0.05, 28), [-width * 0.1, up, 0], ALONG_X)
    still.add('steel', cylinder(0.006, 0.05, 12), [-width * 0.1, up + 0.055, 0])
    still.add(colour, roundedBox(0.13, 0.008, 0.018, 0.003), [-width * 0.1 + 0.045, up + 0.08, 0])
    still.add('brass', cylinder(JOINT * 2, 0.13, 24, JOINT), [width * 0.34, up, 0], ALONG_X)
    ports[id] = { at: [width / 2, up, 0], towards: [1, 0, 0] }
    inlets[id] = [-width * 0.375, up, 0]
  }
  const object = still.build(materials)
  const model = standInPlace(equipment, type, object, [], ports)
  if (!inGround || !body || !ends || path === undefined) return model

  // The pipes in the ground do not belong to the space that it takes in the building.
  const toStage = object.matrixWorld
  const toLocal = new Matrix4().copy(toStage).invert()
  const moved = (at: Point, matrix: Matrix4): Point =>
    new Vector3(...at).applyMatrix4(matrix).toArray()
  const ground = new Parts()
  const routes = [ends.from, ends.to].map((id) => {
    const under = height * 0.75 - (heights[id] ?? 0)
    const route = inGround(moved(inlets[id] ?? [0, 0, 0], toStage), under)
    const mark = id === ends.to ? 'red' : 'blue'
    addPipe(
      ground,
      route.map((at) => moved(at, toLocal)),
      IN_GROUND,
      mark,
    )
    return route
  })
  const pipes = new Group().add(ground.build(materials))
  pipes.name = 'in the ground'
  object.add(pipes)
  const [back = [], forth = []] = routes
  const piece = { radius: IN_GROUND, beside: 1 }
  return {
    ...model,
    ways: {
      [`${body.id}/${path}`]: {
        medium: 'water',
        route: forth,
        radius: IN_GROUND,
        bend: bendOf(IN_GROUND),
        isOpen: false,
        // The water comes back cold, and leaves the network again as hot as it is there.
        branches: [
          { ...piece, route: back.toReversed(), done: [0, 0] },
          { ...piece, route: forth, done: [1, 1] },
        ],
      },
    },
  }
}

const ALONG_X: Point = [0, 0, Math.PI / 2]

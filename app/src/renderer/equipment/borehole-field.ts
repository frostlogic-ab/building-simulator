import { Group, Matrix4, Vector3 } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { bendOf, type InRock, type Share } from '../building/routes'
import { box, Parts, pipe, type Point, roundCorners } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { Assembly, portAcross } from './assembly'
import type { JoinedPart } from './assembled'
import type { Branch, EquipmentModel } from './model'
import { boreholesOf, type EquipmentType, sizesOf } from './type'

/**
 * Where the pipes to boreholes lie in the ground: from and to these places on the stage, for so many
 * boreholes in a row, and so many metres from one to the next.
 */
export type ToBoreholes = (ends: { from: Point; to: Point }, count: number, apart: number) => InRock

/** The radius of the pipes for brine and for refrigerant in the unit, in metres. */
const [BRINE, REFRIGERANT] = [0.025, 0.0175]
/**
 * In the ground, the pipes along the row and those in a borehole. They and the hole are drawn wider
 * than they are, or nobody would see them beside a whole building.
 */
const [ROW, LEG, HOLE] = [0.06, 0.05, 0.36]
/** The inside of a real pipe in a borehole: 40 mm with a wall of 2.4 mm. It tells how fast the brine is. */
const REAL_LEG = 0.0176
/** What passes between the plates is drawn as one wide stream in front of them. */
const BETWEEN_PLATES = 0.045
/** How far behind the middle the brine goes down, and how far in front of it the refrigerant is. */
const [BEHIND, IN_FRONT] = [-0.22, 0.2]
/** No part is higher than this, whatever the field is built for. */
const HIGHEST = { plates: 0.8, pump: 0.38, vessel: 0.82 }

/**
 * Boreholes that cool a refrigerant: in the building a heat exchanger and a pump on a frame, and in
 * the ground a row of boreholes. `toBoreholes` tells where they are. Without it, only what is in the
 * building is there.
 */
export function createBoreholeField(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
  toBoreholes?: ToBoreholes,
): EquipmentModel {
  const it = new Assembly(equipment, type, materials)
  const { width_m: length, height_m: height, depth_m: width } = it.size
  it.putAll('frame', { length, height, width })
  it.putAll('controller-box', { length: 0.4, height: 0.5, width: 0.2 })
  const room = { length: 0.5, height: 0.8, width: 0.5 }
  const [plates] = it.putAll('plate-heat-exchanger', room, { highest: HIGHEST.plates })
  const [pump] = it.putAll('pump', room, { highest: HIGHEST.pump })
  const [vessel] = it.putAll('expansion-vessel', room, { highest: HIGHEST.vessel })
  const boreholes = boreholesOf(type)
  if (!plates || !pump || !boreholes) return it.build()

  addRefrigerant(it, type, plates)
  const ends = addBrine(it, plates, pump, vessel)
  const model = it.build()
  if (!toBoreholes) return model

  const toStage = model.object.matrixWorld
  const moved = (at: Point, matrix: Matrix4): Point =>
    new Vector3(...at).applyMatrix4(matrix).toArray()
  const sizes = sizesOf(boreholes, equipment)
  const count = sizes['boreholes'] ?? 1
  const inRow = Math.max(1, Math.round(count / (sizes['rows'] ?? 1)))
  const laid = toBoreholes(
    { from: moved(ends.leaves, toStage), to: moved(ends.comes, toStage) },
    inRow,
    sizes['spacing'] ?? 1,
  )
  // They do not belong to the space that it takes in the building.
  const ground = drawGround(laid, (at) => moved(at, new Matrix4().copy(toStage).invert()))
  const pipes = new Group().add(ground.build(materials))
  pipes.name = 'in the ground'
  model.object.add(pipes)

  const along =
    (done: 0 | 1) =>
    ({ route, share }: Share): Branch => ({
      route,
      radius: ROW,
      done: [done, done],
      beside: 1 / share,
    })
  const inHole =
    (done: Branch['done']) =>
    (route: readonly Point[]): Branch => ({
      route,
      radius: LEG,
      done,
      beside: count * (REAL_LEG / LEG) ** 2,
    })
  const [path] = Object.keys(boreholes.paths)
  return {
    ...model,
    ways: {
      ...model.ways,
      [`${boreholes.id}/${path ?? ''}`]: {
        medium: 'water',
        route: laid.down[0] ?? [],
        radius: LEG,
        bend: bendOf(LEG),
        isOpen: false,
        branches: [
          ...laid.there.map(along(0)),
          ...laid.down.map(inHole([0, 0.5])),
          ...laid.up.map(inHole([0.5, 1])),
          ...laid.back.map(along(1)),
        ],
      },
    },
  }
}

/** The boreholes in the cut through the rock, with all pipes. */
function drawGround(laid: InRock, toLocal: (at: Point) => Point): Parts {
  const ground = new Parts()
  const lay = (routes: readonly (readonly Point[])[], radius: number) => {
    for (const route of routes) {
      const line = roundCorners(route.map(toLocal), bendOf(radius))
      ground.add('cutPlastic', pipe(line, radius, 0, 16))
    }
  }
  for (const [from, to] of laid.holes) {
    const [top, bottom] = [toLocal(from), toLocal(to)]
    const middle: Point = [top[0], (top[1] + bottom[1]) / 2, top[2]]
    ground.add('borehole', box(HOLE, top[1] - bottom[1], 0.02), middle)
  }
  lay(
    [...laid.there, ...laid.back].map(({ route }) => route),
    ROW,
  )
  lay([...laid.down, ...laid.up], LEG)
  return ground
}

const jointsOf =
  ({ joints }: JoinedPart) =>
  (id: string): Point =>
    joints[id] ?? [0, 0, 0]

/** In on the left at the top of the plates, out below, and over the front to the other port. */
function addRefrigerant(it: Assembly, type: EquipmentType, plates: JoinedPart): void {
  const ends = type.body.find(({ id }) => id === plates.part)?.paths['refrigerant']
  if (!ends) return
  const way = `${plates.part ?? ''}/refrigerant`
  const copper = { medium: 'refrigerant', radius: REFRIGERANT } as const
  const at = jointsOf(plates)
  const [enters, leaves] = [at('primary-in'), at('primary-out')]
  const top = it.size.height_m
  const portX = (id: string) => portAcross(type.connections, id) * it.size.width_m
  const [x0, x1] = [portX(ends.from), portX(ends.to)]
  it.pipe(way, [[x0, top, 0], [x0, enters[1], 0], enters], copper, 0)
  it.flow(
    way,
    throughPlates(it, plates, -0.05, enters[1], leaves[1]),
    between('refrigerant'),
    [0, 1],
  )
  const [beside, over] = [leaves[0] - 0.1, top - 0.14]
  it.pipe(
    way,
    [
      leaves,
      [beside, leaves[1], 0],
      [beside, leaves[1], IN_FRONT],
      [beside, over, IN_FRONT],
      [x1, over, IN_FRONT],
      [x1, over, 0],
      [x1, top, 0],
    ],
    copper,
    1,
  )
  it.portOnTop(ends.from, [x0, top, 0], REFRIGERANT)
  it.portOnTop(ends.to, [x1, top, 0], REFRIGERANT)
}

/**
 * The brine: up from the ground through the pump and the plates, and down again behind them. Gives
 * where it comes up and where it goes down through the floor.
 */
function addBrine(
  it: Assembly,
  plates: JoinedPart,
  pump: JoinedPart,
  vessel: JoinedPart | undefined,
): { comes: Point; leaves: Point } {
  const water = { medium: 'water', radius: BRINE } as const
  const at = jointsOf(plates)
  const [enters, leaves] = [at('secondary-in'), at('secondary-out')]
  const [suction, pushed] = [jointsOf(pump)('inlet'), jointsOf(pump)('outlet')]
  const comes: Point = [suction[0], 0, suction[2]]
  it.pipe(`${pump.part ?? ''}/water`, [comes, suction], water, 0)
  it.flow(`${pump.part ?? ''}/water`, [suction, pushed], water, [0, 1])
  const way = `${plates.part ?? ''}/water`
  const beside = (enters[0] + pushed[0]) / 2
  const over = pushed[1] + 0.1
  it.pipe(
    way,
    [
      pushed,
      [pushed[0], over, pushed[2]],
      [beside, over, pushed[2]],
      [beside, over, enters[2]],
      [beside, enters[1], enters[2]],
      enters,
    ],
    water,
    0,
  )
  it.flow(way, throughPlates(it, plates, 0.05, enters[1], leaves[1]), between('water'), [0, 1])
  const down: Point = [beside, 0, BEHIND]
  it.pipe(
    way,
    [leaves, [beside, leaves[1], leaves[2]], [beside, leaves[1], BEHIND], down],
    water,
    1,
  )
  const into = vessel?.joints['water']
  if (vessel && into) {
    const low = Math.min(into[1], suction[1]) - 0.03
    it.pipe(
      `${vessel.part ?? ''}/water`,
      [[suction[0], low, suction[2]], [into[0], low, suction[2]], [into[0], low, into[2]], into],
      { medium: 'water', radius: BRINE / 2 },
      0,
    )
  }
  return { comes, leaves: down }
}

const between = (medium: 'water' | 'refrigerant') => ({ medium, radius: BETWEEN_PLATES }) as const

/** Up or down in front of the plates, so many metres beside their middle. */
function throughPlates(
  it: Assembly,
  plates: JoinedPart,
  aside: number,
  from: number,
  to: number,
): Point[] {
  const [x] = it.placeOf(plates)
  const z = plates.made.object.scale.z * plates.made.extent.width * 0.5 + BETWEEN_PLATES
  return [
    [x + aside, from, z],
    [x + aside, to, z],
  ]
}

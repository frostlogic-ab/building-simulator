import type { Equipment } from '../../shared/api'
import { box, roundedBox } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { Assembly, portAcross } from './assembly'
import type { JoinedPart } from './assembled'
import type { EquipmentModel } from './model'
import type { Point } from '../scene/geometry'
import type { EquipmentType } from './type'

/** The radius of the pipes for water, and of those for each state of the refrigerant, in metres. */
const WATER = 0.027
const [SUCTION, DISCHARGE, LIQUID, MIXTURE] = [0.028, 0.02, 0.014, 0.017]
/** What passes between the plates is drawn as one wide stream in front of them. */
const BETWEEN_PLATES = 0.045
/** The plates are drawn larger than the ones of a substation, as in the 3D design. */
const PLATES = 1.4

/** How far in front of the middle the refrigerant is, and how far behind it the water. */
const [FRONT, BACK] = [0.36, -0.3]

/** Whether it cools water with refrigerant, and gives the heat to other water. */
export const isChiller = ({ body }: EquipmentType): boolean =>
  ['compressor', 'water-condenser', 'water-evaporator', 'receiver', 'expansion-valve'].every(
    (kind) => body.filter(({ type }) => type === kind).length === 1,
  )

/** The four corners where pipes join an exchanger with plates. */
function cornersOf({ joints }: JoinedPart) {
  const at = (id: string): Point => joints[id] ?? [0, 0, 0]
  return {
    leftHigh: at('primary-in'),
    leftLow: at('primary-out'),
    rightHigh: at('secondary-out'),
    rightLow: at('secondary-in'),
  }
}

/**
 * A chiller in an open casing. The refrigerant goes round in front, from the compressor on the right
 * through the condenser, the receiver and the valve to the evaporator on the left. The pipes with
 * water are behind it.
 */
export function createChiller(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const it = new Assembly(equipment, type, materials)
  const { width_m: width, height_m: height, depth_m: depth } = it.size
  addCasing(it, width, height, depth)

  const part = (kind: string) => type.body.find((body) => body.type === kind)?.id ?? ''
  const [first, second] = [part('water-evaporator'), part('water-condenser')]
  const plates = it.putAll(
    'plate-heat-exchanger',
    { length: 0.5, height: 1, width: 0.4 },
    { scale: PLATES },
  )
  const evaporator = plates.find((shown) => shown.part === first)
  const condenser = plates.find((shown) => shown.part === second)
  const [compressor] = it.putAll('compressor', { length: 0.5, height: 0.8, width: 0.5 })
  const [receiver] = it.putAll('receiver', { length: 0.5, height: 0.2, width: 0.2 })
  const [valve] = it.putAll('expansion-valve', { length: 0.2, height: 0.3, width: 0.2 })
  const pumps = it.putAll('pump', { length: 0.4, height: 0.5, width: 0.6 })
  it.putAll('controller-box', { length: 0.4, height: 0.5, width: 0.2 }, { scale: 1.3 })
  it.putAll('gauge', { length: 0.1, height: 0.1, width: 0.05 }, { scale: 1.2 })
  if (!evaporator || !condenser || !compressor || !receiver || !valve) return it.build()

  const [cold, warm] = [cornersOf(evaporator), cornersOf(condenser)]
  const joint = ({ joints }: JoinedPart, id: string): Point => joints[id] ?? [0, 0, 0]
  const refrigerant = (kind: string) => `${part(kind)}/refrigerant`
  const pipe = (radius: number) => ({ medium: 'refrigerant', radius }) as const

  // Hot gas, from the compressor over the top to the condenser
  const out = joint(compressor, 'outlet')
  const besideCondenser = warm.rightHigh[0] + 0.14
  const over = height - 0.3
  it.pipe(
    refrigerant('compressor'),
    [
      out,
      [out[0], over, out[2]],
      [out[0], over, FRONT],
      [besideCondenser, over, FRONT],
      [besideCondenser, warm.rightHigh[1], FRONT],
      [besideCondenser, warm.rightHigh[1], 0],
      warm.rightHigh,
    ],
    pipe(DISCHARGE),
    1,
  )
  const inFront = (exchanger: JoinedPart) => exchanger.made.extent.width * PLATES * 0.5 + 0.05
  const upright = (exchanger: JoinedPart, from: number, to: number): Point[] => {
    const [x] = it.placeOf(exchanger)
    const z = inFront(exchanger)
    return [
      [x, from, z],
      [x, to, z],
    ]
  }
  it.flow(
    refrigerant('water-condenser'),
    upright(condenser, warm.rightHigh[1], warm.rightLow[1]),
    pipe(BETWEEN_PLATES),
    [0, 1],
  )

  // Liquid, down to the receiver and on to the valve
  const [enters, leaves] = [joint(receiver, 'inlet'), joint(receiver, 'outlet')]
  it.pipe(
    refrigerant('water-condenser'),
    [
      warm.rightLow,
      [besideCondenser, warm.rightLow[1], 0],
      [besideCondenser, warm.rightLow[1], enters[2]],
      [besideCondenser, enters[1], enters[2]],
      enters,
    ],
    pipe(LIQUID),
    1,
  )
  it.pipe(refrigerant('receiver'), [leaves, joint(valve, 'inlet')], pipe(LIQUID), 1)

  // Behind the valve it boils already, and takes up heat until all of it is gas.
  const dropped = joint(valve, 'outlet')
  const besideEvaporator = cold.rightLow[0] + 0.09
  it.pipe(
    refrigerant('expansion-valve'),
    [
      dropped,
      [besideEvaporator, dropped[1], dropped[2]],
      [besideEvaporator, cold.rightLow[1], dropped[2]],
      [besideEvaporator, cold.rightLow[1], 0],
      cold.rightLow,
    ],
    pipe(MIXTURE),
    1,
  )
  it.flow(
    refrigerant('water-evaporator'),
    upright(evaporator, cold.rightLow[1], cold.rightHigh[1]),
    pipe(BETWEEN_PLATES),
    [0, 1],
  )
  const back = joint(compressor, 'inlet')
  const beforeCompressor = back[0] - 0.1
  it.pipe(
    refrigerant('water-evaporator'),
    [
      cold.rightHigh,
      [besideEvaporator, cold.rightHigh[1], 0],
      [besideEvaporator, cold.rightHigh[1], FRONT],
      [beforeCompressor, cold.rightHigh[1], FRONT],
      [beforeCompressor, back[1], FRONT],
      [beforeCompressor, back[1], back[2]],
      back,
    ],
    pipe(SUCTION),
    1,
  )

  // Each water comes through its pump, and leaves the exchanger at the other end.
  for (const [id, corners] of [
    [first, { into: cold.leftHigh, from: cold.leftLow }],
    [second, { into: warm.leftLow, from: warm.leftHigh }],
  ] as const) {
    addWater(it, type, id, corners, pumps)
  }
  return it.build()
}

/** The pipes of one water: down to its pump, to the exchanger, and up again to its port. */
function addWater(
  it: Assembly,
  { body, connections }: EquipmentType,
  exchanger: string,
  { into, from }: { into: Point; from: Point },
  pumps: readonly JoinedPart[],
): void {
  const water = { medium: 'water', radius: WATER } as const
  const ends = body.find(({ id }) => id === exchanger)?.paths['water']
  const pump = body.find(({ type, paths }) => type === 'pump' && paths['water']?.to === ends?.from)
  const placed = pumps.find(({ part }) => part === pump?.id)
  const [suction, pushed] = [placed?.joints['inlet'], placed?.joints['outlet']]
  const comes = pump?.paths['water']?.from
  if (!ends || !pump || !suction || !pushed || comes === undefined) return
  const top = it.size.height_m
  const portX = (id: string) => portAcross(connections, id) * it.size.width_m
  const [x0, x1] = [portX(comes), portX(ends.to)]
  const under = suction[1] - 0.2
  // Beside the pump, down to where the water enters it from below
  const aside = suction[0] + (x0 > suction[0] ? 0.16 : -0.16)
  it.pipe(
    `${pump.id}/water`,
    [
      [x0, top, 0],
      [x0, top - 0.2, 0],
      [x0, top - 0.2, BACK],
      [aside, top - 0.2, BACK],
      [aside, under, BACK],
      [suction[0], under, BACK],
      suction,
    ],
    water,
    0,
  )
  it.flow(`${pump.id}/water`, [suction, pushed], water, [0, 1])
  const beside = into[0] - 0.1
  const above = Math.max(pushed[1] + 0.1, into[1])
  it.pipe(
    `${exchanger}/water`,
    [
      pushed,
      [pushed[0], above, BACK],
      [beside, above, BACK],
      [beside, into[1], BACK],
      [beside, into[1], into[2]],
      into,
    ],
    water,
    0,
  )
  const [x] = [(into[0] + from[0]) / 2 + 0.18]
  it.flow(
    `${exchanger}/water`,
    [
      [x, into[1], -0.05],
      [x, from[1], -0.05],
    ],
    water,
    [0, 1],
  )
  const outside = from[0] - 0.2
  const high = top - 0.12
  it.pipe(
    `${exchanger}/water`,
    [from, [outside, from[1], 0], [outside, high, 0], [x1, high, 0], [x1, top, 0]],
    water,
    1,
  )
  it.portOnTop(comes, [x0, top, 0], WATER)
  it.portOnTop(ends.to, [x1, top, 0], WATER)
}

/** A base, posts and a roof. The walls are clear plastic, so that the circuit can be seen. */
function addCasing(it: Assembly, width: number, height: number, depth: number): void {
  const { still, doors } = it
  const [w, d, wall] = [width - 0.1, depth - 0.1, height - 0.21]
  const middle = 0.14 + wall / 2
  still.add('frame', box(w, 0.12, d), [0, 0.08, 0])
  still.add('casing', roundedBox(w, 0.05, d, 0.02), [0, height - 0.045, 0])
  still.add('casing', box(w - 0.04, wall, 0.03), [0, middle, -d / 2 + 0.015])
  for (const x of [-1, 1]) {
    for (const z of [-1, 1]) {
      const at = [x * (w / 2 - 0.025), middle, z * (d / 2 - 0.025)] as const
      still.add('aluminium', box(0.05, wall, 0.05), at)
    }
    doors.add('acrylic', box(0.015, wall - 0.04, d - 0.1), [x * (w / 2 - 0.01), middle, 0])
  }
  doors.add('acrylic', box(w - 0.1, wall - 0.04, 0.012), [0, middle, d / 2 - 0.012])
}

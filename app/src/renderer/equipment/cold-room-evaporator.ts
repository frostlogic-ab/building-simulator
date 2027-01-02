import type { Equipment } from '../../shared/api'
import { box, type Point, roundedBox } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { Assembly } from './assembly'
import { DEFROST, type GoodsLimits, keepsGoods, stateOfCabinet } from './cold-goods'
import { MeltWater } from './melt-water'
import type { EquipmentModel } from './model'
import { StateLamp } from './state-lamp'
import type { EquipmentType } from './type'

/** The radius of the pipes for liquid, for what boils and for gas, in metres. */
const [LIQUID, MIXTURE, GAS] = [0.01, 0.012, 0.018]
/** The sheet metal around it, in metres. */
const SHEET = 0.012
/** The radius of its lamp, which is seen from the floor, in metres. */
const LAMP = 0.024
/** From its side to the pipes there. */
const BESIDE = 0.06

/**
 * Whether it cools the air of a room with refrigerant that comes from elsewhere. A cabinet for food does
 * that too, but does not look like it.
 */
export const isColdRoomEvaporator = ({ body, connections, look }: EquipmentType): boolean =>
  look.shapes.some(({ shape }) => shape === 'evaporator') &&
  body.every(({ type }) => type !== 'compressor') &&
  connections.some(({ medium }) => medium === 'refrigerant')

/**
 * A casing that hangs from the ceiling, with fans in front of the fins. The liquid comes to its valve
 * at the left end, and the gas leaves at the right one. `limits` are those of the goods in the room.
 */
export function createColdRoomEvaporator(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
  limits?: GoodsLimits,
): EquipmentModel {
  const it = new Assembly(equipment, type, materials)
  const { width_m: width, height_m: height, depth_m: depth } = it.size
  const { still, doors } = it
  const long = width - 0.26
  const [low, high] = [0.13, height - 0.04]
  const tall = high - low
  const [back, front] = [-depth / 2 + 0.06, depth / 2 - 0.12]
  const deep = front - back
  const z = (front + back) / 2

  const [coil] = it.putAll('evaporator', {
    length: long - 0.03,
    height: tall - 0.05,
    width: deep * 0.6,
  })
  const fans = it.putAll('axial-fan', { length: 0.46, height: 0.46, width: 0.09 })
  it.putAll('heating-rods', { length: long - 0.06, height: 0.04, width: deep * 0.55 })
  const [valve] = it.putAll(
    'expansion-valve',
    { length: 0.12, height: 0.22, width: 0.08 },
    {
      turn: [0, 0, Math.PI / 2],
    },
  )

  // The front with the fans and the top turn to glass, so that the fins and their frost are seen.
  doors.add('casing', roundedBox(long, SHEET, deep, 0.004), [0, high, z])
  const radius = fans[0] ? fans[0].made.extent.length / 2 : 0
  const holes = fans.map((fan) => it.placeOf(fan)[0]).toSorted((a, b) => a - b)
  const edges = [-long / 2, ...holes.flatMap((x) => [x - radius, x + radius]), long / 2]
  for (let i = 0; i < edges.length; i += 2) {
    const [from = 0, to = 0] = [edges[i], edges[i + 1]]
    if (to - from < 0.005) continue
    doors.add('casing', box(to - from, tall, SHEET), [(from + to) / 2, (low + high) / 2, front])
  }
  const [, fanY] = fans[0] ? it.placeOf(fans[0]) : [0, 0, 0]
  for (const x of holes) {
    for (const [from, to] of [
      [low, fanY - radius],
      [fanY + radius, high],
    ] as const) {
      if (to - from < 0.005) continue
      doors.add('casing', box(2 * radius, to - from, SHEET), [x, (from + to) / 2, front])
    }
  }
  for (const side of [-1, 1]) {
    still.add('casing', box(SHEET, tall, deep), [(side * long) / 2, (low + high) / 2, z])
    // What it hangs from
    still.add('galvanised', box(0.03, 0.19, 0.03), [
      side * long * 0.42,
      height + 0.055,
      back + 0.05,
    ])
    still.add('galvanised', box(0.03, 0.19, 0.03), [
      side * long * 0.42,
      height + 0.055,
      front - 0.05,
    ])
  }
  // The tray that catches the melted water, and its drain
  still.add('galvanised', roundedBox(long + 0.02, 0.012, deep + 0.06, 0.004), [0, low - 0.045, z])
  for (const edge of [back - 0.03, front + 0.03]) {
    still.add('galvanised', box(long + 0.02, 0.04, 0.006), [0, low - 0.03, edge])
  }
  const drain = [long * 0.44, back + 0.04] as const
  still.add('dark', box(0.03, 0.05, 0.03), [drain[0], low - 0.07, drain[1]])

  const paths = (kind: string) => type.body.find((part) => part.type === kind)
  const [evaporator, expansion, fan] = ['air-evaporator', 'expansion-valve', 'fan'].map(paths)
  const flow = evaporator?.paths['refrigerant']
  if (!coil || !valve || !evaporator || !expansion || !flow) return it.build()
  const [cx, cy, cz] = it.placeOf(coil)
  const side = long / 2 + BESIDE
  const [liquid, gas] = [expansion.paths['refrigerant']?.from ?? '', flow.to]
  const pipe = (radius: number) => ({ medium: 'refrigerant', radius }) as const
  const { inlet, outlet } = valve.joints
  if (!inlet || !outlet) return it.build()
  // The valve is turned, so that the liquid enters it from above.
  const [above, below] = inlet[1] > outlet[1] ? [inlet, outlet] : [outlet, inlet]
  const into: Point = [-long / 2, low + 0.06, cz]
  const comes: Point = [above[0], height, above[2]]
  it.pipe(`${expansion.id}/refrigerant`, [comes, above], pipe(LIQUID), 0)
  it.flow(`${expansion.id}/refrigerant`, [above, below], pipe(MIXTURE), [0, 1])
  it.pipe(
    `${expansion.id}/refrigerant`,
    [below, [below[0], into[1], below[2]], [below[0], into[1], cz], into],
    pipe(MIXTURE),
    1,
  )
  // To and fro through the tubes, from the bottom to the top
  const rows = 4
  const snake = Array.from({ length: rows }, (_, i): Point[] => {
    const y = into[1] + (i / (rows - 1)) * (tall - 0.14)
    const end = long / 2 - 0.05
    return i % 2 === 0
      ? [
          [cx - end, y, cz],
          [cx + end, y, cz],
        ]
      : [
          [cx + end, y, cz],
          [cx - end, y, cz],
        ]
  }).flat()
  const last = snake.at(-1) ?? into
  const turned: Point = [long / 2, last[1], cz]
  it.flow(`${evaporator.id}/refrigerant`, [into, ...snake, turned], pipe(GAS), [0, 1])
  it.pipe(
    `${evaporator.id}/refrigerant`,
    [turned, [side, turned[1], cz], [side, turned[1], 0], [side, height, 0]],
    pipe(GAS),
    1,
  )
  it.portOnTop(liquid, comes, LIQUID)
  it.portOnTop(gas, [side, height, 0], GAS)

  // The air comes in from behind, and the fans throw it through the room.
  const air = { medium: 'air', radius: tall * 0.45, bend: 0, isOpen: true } as const
  it.ways[`${evaporator.id}/air`] = {
    ...air,
    route: [
      [0, cy, back - 0.4],
      [0, cy, cz],
    ],
    branches: holes.map((x) => ({
      route: [
        [x, cy, back - 0.4],
        [x, cy, cz + deep * 0.3],
      ],
      radius: tall * 0.42,
      done: [0, 1],
      beside: holes.length,
    })),
  }
  if (fan) {
    it.ways[`${fan.id}/air`] = {
      ...air,
      route: [
        [0, cy, cz],
        [0, cy, front],
      ],
      branches: [],
      blows: {
        from: holes.map((x) => ({ at: [x, fanY, front + 0.06], towards: [0, 0, 1], radius })),
        back: [0, cy, back - 0.4],
      },
    }
  }
  const tray = { y: low - 0.045, z, deep: deep + 0.06, drain }
  const place = { at: it.placeOf(coil), room: coil.made.extent }
  const water = new MeltWater(place, tray, materials)
  const at: Point = [long / 2 - 0.065, low + 0.06, front + 0.016]
  const lamp = keepsGoods(type) ? new StateLamp(at, materials, LAMP) : undefined
  // On a dark plate, because the casing is nearly white
  if (lamp) still.add('dark', box(0.09, 0.09, 0.01), [at[0], at[1], front + 0.01])
  return withDefrost(it.build(), `${equipment.id}/${evaporator.id}`, water, lamp, limits)
}

/** Lets water run from the coil as it melts, and the lamp tell how the cooler is, if it has one. */
function withDefrost(
  base: EquipmentModel,
  coil: string,
  water: MeltWater,
  lamp: StateLamp | undefined,
  limits: GoodsLimits | undefined,
): EquipmentModel {
  const { id, object } = base
  object.add(water.object)
  if (lamp) object.add(lamp.object)
  object.updateMatrixWorld(true)
  // For how many pictures time has stood still
  let stood = 0
  return {
    ...base,
    update: (readings, seconds) => {
      base.update(readings, seconds)
      stood = seconds > 0 ? 0 : stood + 1
      const defrost = readings.status?.(`${id}/defrost`) ?? DEFROST.none
      water.run(
        readings.frost?.(coil)?.drains ?? 0,
        defrost,
        seconds,
        stood > 2 ? Infinity : seconds,
      )
      const [hasPower, isOn] = [readings.hasPower?.(id) !== false, readings.isOn(`${id}/on`)]
      const goods = readings.number(`${id}/goods`)
      lamp?.show(stateOfCabinet({ hasPower, isOn, defrost, goods }, limits), seconds)
    },
    describe: () => {
      const seen = [
        ...(lamp ? [lamp.inWords] : []),
        ...(water.runs > 0.01 ? ['water runs from the coil'] : []),
      ].join(', ')
      const text = base.describe()
      return seen ? `${text}${text.includes(':') ? ', ' : ': '}${seen}` : text
    },
  }
}

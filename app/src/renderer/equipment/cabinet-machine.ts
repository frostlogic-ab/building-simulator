import type { Point } from '../scene/geometry'
import { box, cylinder } from '../scene/geometry'
import type { Assembly } from './assembly'
import type { AirWay, CabinetLook } from './cabinet-looks'
import type { Branch } from './model'
import type { JoinedPart } from './assembled'
import { count, QUARTER } from './parts/shapes'
import type { BodyPart, EquipmentType } from './type'

/** The radius of the pipes for liquid, for what boils and for gas, in metres. */
const [LIQUID, MIXTURE, GAS] = [0.01, 0.012, 0.016]
/** From the edge of the cabinet to the middle of its valve. */
const VALVE = 0.25
/** One fan for so many metres, and one stream of air. */
const [FAN_EACH, AIR_EACH] = [1.25, 0.6]
/** How wide the gap is through which the air comes down in front of the goods, in metres, and up behind them. */
const [CURTAIN, BEHIND] = [0.09, 0.06]
/** Liquid boils along so many tubes that lie over each other in the picture. */
const TUBES = 4

const ofType = ({ body }: EquipmentType, kind: string): BodyPart | undefined =>
  body.find(({ type }) => type === kind)

const pipe = (radius: number) => ({ medium: 'refrigerant', radius }) as const

/** A place as equipment.json would give it. */
const placed = (shape: string, { id }: BodyPart, [x, y, z]: Point) => ({
  shape,
  part: id,
  position: { x_m: x, y_m: -z, z_m: y },
})

/**
 * Puts what cools a cabinet into it: the coil, its fans and its valve, with the pipes, and the tray under
 * them. With `fromBelow`, the pipes come out of the floor.
 */
export function addMachine(
  it: Assembly,
  type: EquipmentType,
  look: CabinetLook,
  fromBelow: boolean,
): void {
  const width = it.size.width_m
  const coil = ofType(type, 'air-evaporator')
  const fan = type.body.find(
    ({ type: kind, paths }) => kind === 'fan' && paths['air']?.from === coil?.paths['air']?.to,
  )
  const valve = ofType(type, 'expansion-valve')
  const rods = ofType(type, 'defrost-heater')
  const { at, room } = look.coil
  const isInside = true
  const fans = Math.max(1, Math.round(width / FAN_EACH))
  if (fan) {
    const size = 2 * look.fans.radius
    for (const i of count(fans)) {
      const x = at[0] + ((i + 0.5) / fans - 0.5) * room.length
      it.put(
        placed('axial-fan', fan, [x, look.fans.y, look.fans.z]),
        { length: size, height: size, width: 0.07 },
        // It blows away from the coil.
        { isInside, turn: [0, look.fans.z > at[2] ? 0 : Math.PI, 0] },
      )
    }
  }
  if (rods) {
    const under = [at[0], at[1] - room.height / 2 - 0.008, at[2]] as const
    it.put(
      placed('heating-rods', rods, under),
      { ...room, length: room.length - 0.06, height: 0.03 },
      { isInside },
    )
  }
  addTray(it, look)
  if (!coil || !valve) return
  const fins = it.put(placed('evaporator', coil, at), room, { isInside })
  const needle = it.put(
    placed('expansion-valve', valve, [-width / 2 + VALVE, at[1], at[2] + room.width * 0.2]),
    { length: 0.12, height: 0.22, width: 0.08 },
    { isInside, turn: [0, 0, QUARTER], scale: Math.min(1, room.height / 0.2) },
  )
  addAir(it, look, coil, fan, ofType(type, 'display-case'))
  const own = ofType(type, 'compressor')
  if (own) addOwnPlant(it, type, { coil, valve, compressor: own }, fins, needle)
  else addPipes(it, look, { coil, valve }, fins, needle, fromBelow)
}

/** What catches the melted frost, and the clear pipe through which it drains. */
function addTray({ within, size }: Assembly, { tray, coil }: CabinetLook): void {
  const { length } = coil.room
  within.add('galvanised', box(length + 0.04, 0.006, tray.deep), [coil.at[0], tray.y, tray.z])
  for (const side of [-1, 1]) {
    const edge = [coil.at[0], tray.y + 0.012, tray.z + (side * tray.deep) / 2] as const
    within.add('galvanised', box(length + 0.04, 0.03, 0.005), edge)
  }
  within.add('dark', cylinder(0.018, 0.02, 10), [drainOf(size.width_m), tray.y, tray.z])
}

/** Where the water leaves the tray: near the right end. */
export const drainOf = (width: number): number => width / 2 - 0.2

/** To and fro through the tubes of the coil, from the bottom to the top. */
function snakeOf({ at: [x, y, z], room }: CabinetLook['coil']): Point[] {
  const end = room.length / 2 - 0.04
  return count(TUBES).flatMap((i): Point[] => {
    const up = y + (i / (TUBES - 1) - 0.5) * room.height * 0.7
    const [from, to] = i % 2 === 0 ? [-end, end] : [end, -end]
    return [
      [x + from, up, z],
      [x + to, up, z],
    ]
  })
}

interface Cools {
  readonly coil: BodyPart
  readonly valve: BodyPart
}

/** Where a pipe joins a part. */
const jointOf = ({ joints }: JoinedPart, name: 'inlet' | 'outlet'): Point =>
  joints[name] ?? [0, 0, 0]

/** The valve, and the way to it and from it to the coil. `from` is where the liquid comes from. */
function addValve(
  it: Assembly,
  { valve, coil }: Cools,
  from: readonly Point[],
  fins: JoinedPart,
  needle: JoinedPart,
): Point[] {
  const [inlet, outlet] = [jointOf(needle, 'inlet'), jointOf(needle, 'outlet')]
  const way = `${valve.id}/refrigerant`
  const [above, below] = inlet[1] > outlet[1] ? [inlet, outlet] : [outlet, inlet]
  const last = from.at(-1) ?? above
  const into = jointOf(fins, 'inlet')
  it.pipe(way, [...from, [above[0], last[1], above[2]], above], pipe(LIQUID), 0, it.within)
  it.flow(way, [above, below], pipe(MIXTURE), [0, 1])
  const turn = Math.min(below[1], into[1]) - 0.02
  it.pipe(
    way,
    [
      below,
      [below[0], turn, below[2]],
      [below[0], turn, into[2]],
      [below[0], into[1], into[2]],
      into,
    ],
    pipe(MIXTURE),
    1,
    it.within,
  )
  const [x, top, z] = jointOf(fins, 'outlet')
  const snake = snakeOf({
    at: [(into[0] + x) / 2, (into[1] + top) / 2, z],
    room: fins.made.extent,
  })
  it.flow(
    `${coil.id}/refrigerant`,
    [into, ...snake, [x, snake.at(-1)?.[1] ?? into[1], z]],
    pipe(GAS),
    [0, 1],
  )
  return [[x, snake.at(-1)?.[1] ?? into[1], z]]
}

/** The pipes from the plant elsewhere in the building, and back to it. */
function addPipes(
  it: Assembly,
  { inlet: comes }: CabinetLook,
  parts: Cools,
  fins: JoinedPart,
  needle: JoinedPart,
  fromBelow: boolean,
): void {
  const { width_m: width } = it.size
  const [liquid, gas] = [
    parts.valve.paths['refrigerant']?.from,
    parts.coil.paths['refrigerant']?.to,
  ]
  if (liquid === undefined || gas === undefined) return
  const across = comes.atEnds && !fromBelow ? width / 2 - 0.05 : width * 0.4
  const port = (x: number): Point => [x, fromBelow ? 0.1 : comes.y, comes.z]
  const [from, to] = [port(-across), port(across)]
  const level = (needle.joints['inlet']?.[1] ?? 0.3) + 0.05
  const leaves = addValve(it, parts, [from, [from[0], level, from[2]]], fins, needle)
  const [out] = leaves
  if (!out) return
  const beside: Point = [Math.max(out[0] + 0.05, to[0]), out[1], out[2]]
  it.pipe(
    `${parts.coil.id}/refrigerant`,
    [out, beside, [beside[0], out[1], to[2]], [to[0], out[1], to[2]], to],
    pipe(GAS),
    1,
    it.within,
  )
  for (const [id, at, radius] of [
    [liquid, from, LIQUID],
    [gas, to, GAS],
  ] as const) {
    if (fromBelow) it.ports[id] = { at, towards: [0, -1, 0] }
    else it.portOnTop(id, at, radius)
  }
}

/** The compressor, the condenser and the receiver of a cabinet that only needs electricity. */
function addOwnPlant(
  it: Assembly,
  type: EquipmentType,
  parts: Cools & { compressor: BodyPart },
  fins: JoinedPart,
  needle: JoinedPart,
): void {
  const [condenser, receiver] = [ofType(type, 'air-condenser'), ofType(type, 'receiver')]
  const fan = type.body.find(
    ({ type: kind, paths }) => kind === 'fan' && paths['air']?.from === condenser?.paths['air']?.to,
  )
  const { width_m: width, depth_m: depth } = it.size
  const back = -depth / 2 + 0.07
  const isInside = true
  const machine = it.put(
    placed('compressor', parts.compressor, [-width / 2 + 0.3, 0.28, 0.06]),
    { length: 0.84, height: 0.44, width: 0.44 },
    { isInside, scale: 0.52 },
  )
  if (!condenser || !receiver) return
  const [x, y, z] = [width / 2 - 0.3, 0.31, 0.04]
  it.put(
    placed('coil', condenser, [x, y, z]),
    { length: 0.08, height: 0.32, width: 0.4 },
    { isInside, turn: [0, QUARTER, 0] },
  )
  if (fan) {
    it.put(
      placed('axial-fan', fan, [x, y, z + 0.13]),
      { length: 0.3, height: 0.3, width: 0.07 },
      { isInside },
    )
    // Out through the grille, and up in front of the doors a little
    it.ways[`${fan.id}/air`] = {
      ...AIR,
      route: [
        [x, y, z],
        [x, y, depth / 2 + 0.5],
      ],
      branches: [
        {
          route: [
            [x, y, z + 0.13],
            [x, y, depth / 2 + 0.2],
            [x, y + 0.16, depth / 2 + 0.6],
          ],
          radius: 0.15,
          done: [0, 1],
          beside: 1,
        },
      ],
    }
  }
  const tank = it.put(
    placed('receiver', receiver, [0.02, 0.19, back + 0.12]),
    { length: 1.25, height: 0.36, width: 0.36 },
    { isInside, scale: 0.26 },
  )
  const { inlet: hot, outlet: leaves } = tank.joints
  const { inlet: sucks, outlet: blows } = machine.joints
  if (!hot || !leaves || !sucks || !blows) return
  const entry: Point = [x - 0.17, y + 0.12, z - 0.06]
  const exit: Point = [x - 0.17, y - 0.12, z - 0.06]
  const liquid = [
    leaves,
    [-width / 2 + 0.1, leaves[1], leaves[2]],
    [-width / 2 + 0.1, leaves[1], back],
    [-width / 2 + 0.1, (needle.joints['inlet']?.[1] ?? 1.8) + 0.05, back],
  ] as const
  const [out] = addValve(it, parts, liquid, fins, needle)
  if (!out) return
  const right = width / 2 - 0.08
  it.pipe(
    `${parts.coil.id}/refrigerant`,
    [
      out,
      [right, out[1], out[2]],
      [right, out[1], back],
      [right, 0.5, back],
      [sucks[0], 0.5, back],
      [sucks[0], 0.5, sucks[2]],
      sucks,
    ],
    pipe(GAS),
    1,
    it.within,
  )
  it.flow(`${parts.compressor.id}/refrigerant`, [sucks, blows], pipe(LIQUID), [0, 1])
  it.pipe(
    `${parts.compressor.id}/refrigerant`,
    [
      blows,
      [blows[0], 0.47, blows[2]],
      [entry[0], 0.47, blows[2]],
      [entry[0], 0.47, entry[2]],
      entry,
    ],
    pipe(LIQUID),
    1,
    it.within,
  )
  it.flow(
    `${condenser.id}/refrigerant`,
    [entry, [x + 0.15, entry[1], entry[2]], [x + 0.15, exit[1], exit[2]], exit],
    pipe(LIQUID),
    [0, 1],
  )
  it.pipe(
    `${condenser.id}/refrigerant`,
    [exit, [exit[0], exit[1], hot[2]], [exit[0], hot[1], hot[2]], hot],
    pipe(LIQUID),
    1,
    it.within,
  )
  it.flow(`${receiver.id}/refrigerant`, [hot, leaves], pipe(LIQUID), [0, 1])
}

const AIR = { medium: 'air', radius: 0.15, bend: 0.16, isOpen: true } as const

/** The air that goes round in the cabinet, as streams beside each other. */
function addAir(
  it: Assembly,
  { air, coil: { room } }: CabinetLook,
  coil: BodyPart,
  fan: BodyPart | undefined,
  display: BodyPart | undefined,
): void {
  const width = it.size.width_m
  const add = (
    part: BodyPart | undefined,
    way: AirWay,
    each: number,
    area: number,
    radius: number,
  ) => {
    if (!part) return
    const streams = Math.max(2, Math.round(width / each))
    const branches = count(streams).map((i): Branch => {
      const x = ((i + 0.5) / streams - 0.5) * (width - 0.1)
      const route = way.map(([y, z]): Point => [x, y, z])
      return { route, radius, done: [0, 1], beside: streams, area }
    })
    it.ways[`${part.id}/air`] = { ...AIR, route: branches[0]?.route ?? [], branches }
  }
  add(coil, air.toCoil, 2 * AIR_EACH, room.length * room.height * 0.6, 0.08)
  add(fan, air.up, 2 * AIR_EACH, width * BEHIND, 0.07)
  add(display, air.down, AIR_EACH, width * CURTAIN, 0.13)
}

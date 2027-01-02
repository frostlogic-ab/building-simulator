import type { Color } from 'three/webgpu'
import type { Flow, Room } from '../../shared/api'
import type { ConnectionWay, Opening } from '../equipment/connections'
import type { Branch, Way } from '../equipment/model'
import { type Point, roundCorners, spacedEvenly } from '../scene/geometry'
import type { Spills } from './cold-air'
import { colourOf } from './scales'

/** One line along which air, water or electricity moves on the stage. */
export interface Stream {
  /** Whose flow it shows, by the id in the state of the core. */
  flow: string
  medium: 'air' | 'water' | 'refrigerant' | 'electricity'
  /** From where the medium normally comes to where it goes. */
  route: readonly Point[]
  /** From the middle to the inside of a bend. */
  bend: number
  /** Of the duct or the pipe, or how far from the middle the air spreads. */
  radius: number
  /** Whether a duct or a pipe is around it. Then the whole of it has a colour. */
  isFull: boolean
  /** How the air spreads: evenly, more and more, or less and less. */
  spreads: 'evenly' | 'outwards' | 'inwards'
  /** The opening that the medium passes, in m². It decides how fast it moves. */
  area: number
  /** How much of the change in temperature is done at its start and at its end. All of it without this. */
  done?: readonly [number, number]
  /** The room whose air rises here, because what the flow heats is warmer than it. */
  risesIn?: string
  /** The room that heat falls into here, from what the flow heats above it. */
  fallsIn?: string
  /** The room that cold air sinks into here, from what the flow cools above it. */
  sinksIn?: string
  /** The display case that cold air falls out of here, and the room that it falls into. */
  spills?: Spills
  /** The flow whose start is as warm as the end of this one: the air that leaves the room. */
  endsAs?: string
  /** Other flows that are in it too, such as the hot water that falls from a tap with the cold. */
  mixedWith?: readonly string[]
}

/** How a stream looks at one moment. */
export interface Look {
  /** On the stage, in metres a second. Below zero, it goes backwards. */
  speed: number
  /** From 0, nothing moves, to 1. */
  strength: number
}

/** The usual speed in a duct and in a pipe in m/s, and how much of it is shown. */
const MOTION = {
  // Real speeds: air at half of it, or the eye cannot follow. Water at three times, or it creeps.
  air: { usual: 3, shown: 0.5 },
  water: { usual: 0.2, shown: 3 },
} as const

const STILL: Look = { speed: 0, strength: 0 }

/** A smaller share of the usual speed than this is a leak that nobody would see. */
const LEAST = 0.01

/** How a stream moves when so many litres a second pass it. It never moves without a flow. */
export function lookOf({ medium, area }: Pick<Stream, 'medium' | 'area'>, litres: number): Look {
  if (medium !== 'air' && medium !== 'water') return STILL
  const { usual, shown } = MOTION[medium]
  const velocity = litres / 1000 / area
  const share = Math.abs(velocity) / usual
  if (share < LEAST) return STILL
  return { speed: velocity * shown, strength: Math.min(1, 0.35 + 0.65 * share) }
}

/** How fast it really is in a duct or a pipe that shows this speed on the stage, in m/s. */
export const velocityOf = (medium: keyof typeof MOTION, speed: number): number =>
  Math.abs(speed) / MOTION[medium].shown

/** How fast every pulse in a cable moves, in m/s. Real electricity is far too fast to be seen. */
const PULSE = 2.2
/** With so many kW a pulse is as strong as it gets, and with fewer than the least one there is none. */
const [FULL_POWER, LEAST_POWER] = [10, 0.0005]

/**
 * How the pulses in a cable look when so many kW pass it. The pulses are a symbol, but which way
 * they go and how strong they are is real. In a dead cable there are none.
 */
export function lookOfPower(power: number): Look {
  const size = Math.abs(power)
  if (size < LEAST_POWER) return STILL
  // The root lets a small load be seen beside a large one.
  const share = Math.sqrt(Math.min(1, size / FULL_POWER))
  return { speed: PULSE * Math.sign(power), strength: 0.3 + 0.7 * share }
}

/** How fast air rises from something that is this much warmer than it, at most, in m/s. */
const [WARMER, RISING] = [30, 0.35]

/**
 * How the air rises in a room at `room` °C from what a flow of water heats, or how heat falls. Warm water that stands
 * still still heats it.
 */
export function lookOfRising(flow: Flow, room: number): Look {
  const share = ((flow.start + flow.end) / 2 - room) / WARMER
  // Less than one degree moves no air that anyone would notice.
  if (share < 1 / WARMER) return { speed: 0, strength: 0 }
  return { speed: RISING * Math.sqrt(Math.min(1, share)), strength: Math.min(1, 0.3 + share) }
}

/** The air at a warm surface is between both temperatures, and it cools down to that of the room. */
export function colourRising(flow: Flow, room: number, start: Color, end: Color): void {
  colourOf('air', ((flow.start + flow.end) / 2 + room) / 2, start)
  colourOf('air', room, end)
}

/** How much of the difference is left where the heat arrives, so that it is seen in the room. */
const ARRIVES = 0.3

/** Heat leaves as warm as the water, and what it reaches is a little warmer than the room. */
export function colourFalling(flow: Flow, room: number, start: Color, end: Color): void {
  const water = (flow.start + flow.end) / 2
  colourOf('water', water, start)
  colourOf('air', room + (water - room) * ARRIVES, end)
}

/** The least flow of cold water in l/s that cools anything. */
const LEAST_COLD_WATER = 0.002
/** Cold water is only some degrees colder than the room, but it moves as much air as warm water does. */
const COLD_COUNTS = 3

/** How cold air sinks in a room at `room` °C from what a flow of water cools above it. */
export function lookOfSinking(flow: Flow, room: number): Look {
  // Water that stands still is soon as warm as the room, and cools nothing.
  if (Math.abs(flow.flow) < LEAST_COLD_WATER) return STILL
  const share = ((room - (flow.start + flow.end) / 2) / WARMER) * COLD_COUNTS
  if (share < 1 / WARMER) return STILL
  return { speed: RISING * Math.sqrt(Math.min(1, share)), strength: Math.min(1, 0.35 + share) }
}

/** The air under a beam is between the water and the room, and as warm as the room when it has mixed. */
export function colourSinking(flow: Flow, room: number, start: Color, end: Color): void {
  colourOf('air', ((flow.start + flow.end) / 2 + room) / 2, start)
  colourOf('air', room, end)
}

/** The colours at the start and the end of a stream. They are written to `start` and `end`. */
export function colourStream(
  { medium, endsAs, done: [from, to] = [0, 1] }: Pick<Stream, 'medium' | 'endsAs' | 'done'>,
  flow: Flow,
  flows: ReadonlyMap<string, Flow>,
  start: Color,
  end: Color,
): void {
  if (medium !== 'air' && medium !== 'water') return
  const after = (share: number) => flow.start + (flow.end - flow.start) * share
  colourOf(medium, after(from), start)
  const last = endsAs === undefined ? undefined : flows.get(endsAs)
  colourOf(medium, last ? last.start : after(to), end)
}

/**
 * What passes a stream now. Flows that have mixed are as warm as their shares make them, and one that
 * goes the other way, into a tap, has no share. `undefined` when the core has none of them.
 */
export function flowOf(
  { flow, mixedWith }: Pick<Stream, 'flow' | 'mixedWith'>,
  flows: ReadonlyMap<string, Flow>,
): Flow | undefined {
  if (!mixedWith?.length) return flows.get(flow)
  const all = [flow, ...mixedWith].flatMap((id) => flows.get(id) ?? [])
  const [first] = all
  if (!first) return undefined
  const litres = all.reduce((sum, it) => sum + Math.max(0, it.flow), 0)
  if (litres === 0) return { ...first, flow: 0 }
  const warm = all.reduce((sum, it) => sum + Math.max(0, it.flow) * it.end, 0) / litres
  return { ...first, flow: litres, start: warm, end: warm }
}

const circle = (radius: number) => Math.PI * radius ** 2

/** Refrigerant changes its state on the way through an exchanger, so that has so many pieces. */
const PIECES = 10

/** The pieces of a branch, each with the change that is done along it. */
function inPieces(whole: Stream, branch: Branch): Stream[] {
  const { route, radius, bend = whole.bend, isPipe, mixedWith } = branch
  const [from, to] = branch.done
  const count = from === to || isPipe ? 1 : PIECES
  const line = count === 1 ? route : spacedEvenly(roundCorners(route, bend), 4 * count + 1)
  return Array.from({ length: count }, (_, i): Stream => ({
    ...whole,
    radius,
    route: count === 1 ? line : line.slice(4 * i, 4 * i + 5),
    // The bends are made already.
    bend: count === 1 ? bend : 0,
    done: [from + ((to - from) * i) / count, from + ((to - from) * (i + 1)) / count],
    area: circle(radius),
    ...(mixedWith && { mixedWith }),
  }))
}

/** The streams of a way: one for each of its branches, or one for all of it. */
function ofWay(flow: string, way: Way): Stream[] {
  const { medium, bend, route, radius, branches } = way
  const whole: Stream = {
    flow,
    medium,
    route,
    bend,
    radius,
    isFull: !way.isOpen,
    spreads: 'evenly',
    area: circle(radius),
  }
  if (!branches) return [whole]
  if (medium === 'refrigerant') return branches.flatMap((branch) => inPieces(whole, branch))
  return branches.map(({ beside, falls, area, ...branch }) => ({
    ...whole,
    ...branch,
    isFull: whole.isFull && falls !== true,
    area: area ?? circle(branch.radius) * beside,
  }))
}

/** From one plume of warm air to the next, how high it rises, and how far it stays from the ceiling. */
const [PLUMES, RISES, UNDER_CEILING] = [0.13, 1.5, 0.25]

/** The room that has the middle of a line in it. */
function roomAround(from: Point, to: Point, rooms: readonly RoomSize[]): RoomSize | undefined {
  const [x, y, z] = [(from[0] + to[0]) / 2, from[1], (from[2] + to[2]) / 2]
  return rooms.find(({ position: at, size }) => {
    const [east, north, up] = [x - at.x_m, -z - at.y_m, y - at.z_m]
    const isInside = (value: number, length: number) => value >= 0 && value <= length
    return (
      isInside(east, size.width_m) && isInside(north, size.depth_m) && isInside(up, size.height_m)
    )
  })
}

/** The warm air that rises from what a way heats, up to the ceiling of its room. */
function rising(flow: string, { warms }: Way, rooms: readonly RoomSize[]): Stream[] {
  if (!warms) return []
  const { from, to, towards } = warms
  const y = from[1]
  const room = roomAround(from, to, rooms)
  if (!room) return []
  const high = Math.min(RISES, room.position.z_m + room.size.height_m - UNDER_CEILING - y)
  if (high <= 0) return []
  const length = Math.hypot(to[0] - from[0], to[2] - from[2])
  const plumes = Math.max(2, Math.round(length / PLUMES))
  return Array.from({ length: plumes }, (_, i): Stream => {
    const share = (i + 0.5) / plumes
    // It leans away from the wall, one plume more than the next.
    const at = (up: number, out: number): Point => [
      from[0] + (to[0] - from[0]) * share + towards[0] * out,
      y + high * up,
      from[2] + (to[2] - from[2]) * share + towards[2] * out,
    ]
    const lean = 0.8 + 0.4 * ((i * 0.618) % 1)
    return {
      flow,
      medium: 'air',
      route: [at(0.01, 0), at(0.35, 0.06 * lean), at(0.7, 0.18 * lean), at(1, 0.38 * lean)],
      bend: 0.4,
      radius: 0.09,
      isFull: false,
      spreads: 'outwards',
      area: 1,
      risesIn: room.id,
    }
  })
}

/** From one stream of heat to the next below a plate, and how wide each is. From the 3D design. */
const [APART, WIDE] = [1.2, 0.4]
/** Where the heat fades out, as a part of the height of the plate above the floor. */
const FADES = 0.37

/** The heat that falls from what a way heats, towards the floor of its room. */
function falling(flow: string, { radiates }: Way, rooms: readonly RoomSize[]): Stream[] {
  if (!radiates) return []
  const { from, to } = radiates
  const room = roomAround(from, to, rooms)
  if (!room) return []
  const floor = room.position.z_m
  const high = from[1] - floor
  const count = Math.max(1, Math.round(Math.hypot(to[0] - from[0], to[2] - from[2]) / APART))
  return Array.from({ length: count }, (_, i): Stream => {
    const at = (share: number, up: number): Point => [
      from[0] + (to[0] - from[0]) * share,
      floor + high * up,
      from[2] + (to[2] - from[2]) * share,
    ]
    const share = (i + 0.5) / count
    // It spreads a little to both ends.
    const wider = 0.5 + (share - 0.5) * 1.15
    return {
      flow,
      medium: 'air',
      route: [at(share, 0.99), at(share, 0.65), at(wider, FADES)],
      bend: 0.4,
      radius: WIDE,
      isFull: false,
      spreads: 'outwards',
      area: 1,
      fallsIn: room.id,
    }
  })
}

/** From one stream of cold air to the next below a beam, how wide each is, and how far they drift. */
const [BEAM_APART, BEAM_WIDE, DRIFT] = [1.1, 0.28, 0.9]

/** The cold air that sinks from what a way cools, on both sides of it. */
function sinking(flow: string, { cools }: Way, rooms: readonly RoomSize[]): Stream[] {
  if (!cools) return []
  const { from, to } = cools
  const room = roomAround(from, to, rooms)
  if (!room) return []
  const floor = room.position.z_m
  const high = from[1] - floor
  const [dx, dz] = [to[0] - from[0], to[2] - from[2]]
  const length = Math.hypot(dx, dz) || 1
  const count = Math.max(1, Math.round(length / BEAM_APART))
  return Array.from({ length: count }, (_, i): Stream => {
    const share = (i + 0.5) / count
    const side = i % 2 === 0 ? 1 : -1
    const at = (up: number, aside: number): Point => [
      from[0] + dx * share - (dz / length) * aside * side,
      floor + high * up,
      from[2] + dz * share + (dx / length) * aside * side,
    ]
    return {
      flow,
      medium: 'air',
      route: [at(0.99, 0), at(0.62, 0.12), at(0.3, DRIFT)],
      bend: 0.4,
      radius: BEAM_WIDE,
      isFull: false,
      spreads: 'outwards',
      area: 1,
      sinksIn: room.id,
    }
  })
}

/** How far the air of a fan flies at most, in metres, and how far it stays from the walls and the floor. */
const [THROWS, FROM_WALL] = [4.2, 0.35]

/** The air that fans blow into their room. It sinks on its way, and goes back to them near the floor. */
function thrown(flow: string, { blows }: Way, rooms: readonly RoomSize[], back?: string): Stream[] {
  if (!blows) return []
  const [first] = blows.from
  const room = first && roomAround(first.at, first.at, rooms)
  if (!room) return []
  const { position: at, size } = room
  const inside = ([x, y, z]: Point): Point => [
    Math.min(at.x_m + size.width_m - FROM_WALL, Math.max(at.x_m + FROM_WALL, x)),
    Math.min(at.z_m + size.height_m - 0.2, Math.max(at.z_m + 0.25, y)),
    Math.min(-at.y_m - FROM_WALL, Math.max(-at.y_m - size.depth_m + FROM_WALL, z)),
  ]
  const area = blows.from.reduce((sum, { radius }) => sum + circle(radius), 0)
  return blows.from.map((mouth): Stream => {
    const high = mouth.at[1] - at.z_m
    const on = (metres: number, up: number): Point =>
      inside([
        mouth.at[0] + mouth.towards[0] * metres,
        at.z_m + up,
        mouth.at[2] + mouth.towards[2] * metres,
      ])
    const low = Math.min(0.5, high * 0.5)
    const [x, y, z] = blows.back
    return {
      flow,
      medium: 'air',
      route: [
        mouth.at,
        on(THROWS * 0.55, high * 0.93),
        on(THROWS, Math.max(low, high * 0.5)),
        on(THROWS * 0.5, low),
        inside([(x + mouth.at[0]) / 2, at.z_m + Math.max(low, (y - at.z_m) * 0.6), z]),
      ],
      bend: 0.9,
      radius: mouth.radius * 1.5,
      isFull: false,
      spreads: 'outwards',
      area,
      ...(back !== undefined && { endsAs: back }),
    }
  })
}

type RoomSize = Pick<Room, 'id' | 'position' | 'size'>

/**
 * All streams of a building: through each duct, each pipe, each cable and each part of the equipment, and on
 * from the ducts through the rooms and outdoors.
 */
export function streamsOf(
  connections: ReadonlyMap<string, ConnectionWay>,
  parts: ReadonlyMap<string, Way>,
  rooms: readonly RoomSize[],
): Stream[] {
  const ducts = [...connections].flatMap(([flow, way]) =>
    (way.openings ?? (way.opening ? [way.opening] : [])).map((opening) => ({
      flow,
      radius: opening.radius ?? way.radius,
      opening,
      beside: way.openings?.length ?? 1,
    })),
  )
  return [
    // Pipes that join the same port lie in each other there. The thickest one is seen.
    ...[...connections, ...parts]
      .flatMap(([flow, way]) => ofWay(flow, way))
      .sort((a, b) => a.radius - b.radius),
    ...[...parts].flatMap(([flow, way]) => rising(flow, way, rooms)),
    ...[...parts].flatMap(([flow, way]) => falling(flow, way, rooms)),
    ...[...parts].flatMap(([flow, way]) => sinking(flow, way, rooms)),
    ...[...parts].flatMap(([flow, way]) => thrown(flow, way, rooms, takenBackBy(flow, parts))),
    ...rooms.flatMap((room) =>
      throughRoom(
        room,
        ducts.filter(({ opening }) => opening.room === room.id),
      ),
    ),
    ...ducts.filter(({ opening }) => opening.room === null).map(outdoors),
  ]
}

/** The way through which a machine takes the air of its room in again. It starts as warm as that is. */
const takenBackBy = (flow: string, parts: ReadonlyMap<string, Way>): string | undefined => {
  const [equipment = ''] = flow.split('/')
  return [...parts.keys()].find(
    (id) => id !== flow && id.startsWith(`${equipment}/`) && id.endsWith('/air'),
  )
}

interface DuctEnd {
  flow: string
  radius: number
  /** How many such openings share the flow. */
  beside: number
  opening: Opening
}

/** How much larger than its duct a stream in a room is. The air slows down as much. */
const WIDER_IN_ROOM = 5

/**
 * The fresh air spreads to both sides, sinks, passes the room and rises to where the air leaves.
 * The core mixes the air of a room, so this shows how much passes and how warm it is, and not
 * where exactly it goes.
 */
function throughRoom({ position, size }: RoomSize, ducts: readonly DuctEnd[]): Stream[] {
  const margin = 0.5
  const [x0, x1] = [position.x_m + margin, position.x_m + size.width_m - margin]
  const [z0, z1] = [-position.y_m - size.depth_m + margin, -position.y_m - margin]
  const floor = position.z_m
  const inside = ([x, y, z]: Point): Point => [
    Math.min(x1, Math.max(x0, x)),
    Math.max(floor + 0.3, y),
    Math.min(z1, Math.max(z0, z)),
  ]
  const outlets = ducts.filter(({ opening }) => opening.isOutlet)
  const inlets = ducts.filter(({ opening }) => !opening.isOutlet)
  return outlets.flatMap(({ flow, radius, opening: { at } }) => {
    const far = ({ opening }: DuctEnd) => Math.hypot(opening.at[0] - at[0], opening.at[2] - at[2])
    const inlet = inlets.toSorted((a, b) => far(a) - far(b))[0]
    // Without one, the air goes to the other side of the room and is lost there.
    const to: Point = inlet?.opening.at ?? [x0 + x1 - at[0], floor + 1.2, z0 + z1 - at[2]]
    const [dx, dz] = [to[0] - at[0], to[2] - at[2]]
    const length = Math.hypot(dx, dz) || 1
    const along: Point = [dx / length, 0, dz / length]
    // To the side of the way to the inlet, as far as the room goes
    const across: Point = [-along[2], 0, along[0]]
    const reach = Math.abs(across[2]) > 0.5 ? (z1 - z0) / 2 : (x1 - x0) / 2
    const place = (share: number, side: number, up: number): Point =>
      inside([
        at[0] + along[0] * share * length + across[0] * side * reach,
        up,
        at[2] + along[2] * share * length + across[2] * side * reach,
      ])
    const high = at[1]
    return [-1, 1].flatMap((side) =>
      [0.45, 0.95].map((wide): Stream => ({
        flow,
        medium: 'air',
        route: [
          at,
          place(-0.04, side * wide * 0.6, high - 0.3),
          place(-0.1, side * wide, floor + 1.5),
          place(0.25, side * wide, floor + 0.7),
          place(0.65, side * wide * 0.9, floor + 0.9),
          place(0.95, side * wide * 0.4, floor + 1.7),
          ...(inlet ? [[to[0], to[1] - 0.25, to[2]] as const, to] : []),
        ],
        bend: 1.1,
        radius: 0.4,
        isFull: false,
        spreads: 'outwards',
        area: circle(radius) * WIDER_IN_ROOM,
        ...(inlet && { endsAs: inlet.flow }),
      })),
    )
  })
}

/** Air that goes out rises and drifts away, and air that is taken in comes from nearby. */
function outdoors({ flow, radius, beside, opening: { at, towards, isOutlet } }: DuctEnd): Stream {
  const on = (metres: number, up: number, aside = 0): Point => [
    at[0] + towards[0] * metres + aside,
    at[1] + towards[1] * metres + up,
    at[2] + towards[2] * metres - aside * 0.4,
  ]
  const route = isOutlet
    ? [on(0.3, 0), on(1.3, 0, 0.25), on(2.2, 0, 1.4), on(2.7, 0, 2.6)]
    : [on(1.8, 0.5), on(1, 0.1), on(0, 0)]
  return {
    flow,
    medium: 'air',
    route,
    bend: 0.8,
    radius: isOutlet ? 0.6 : 0.45,
    isFull: false,
    spreads: isOutlet ? 'outwards' : 'inwards',
    area: circle(radius) * 1.5 * beside,
  }
}

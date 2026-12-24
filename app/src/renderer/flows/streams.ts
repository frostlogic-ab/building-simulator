import type { Color } from 'three/webgpu'
import type { Flow, Room } from '../../shared/api'
import type { ConnectionWay, Opening } from '../equipment/connections'
import type { Way } from '../equipment/model'
import type { Point } from '../scene/geometry'
import { colourOf } from './scales'

/** One line along which air or water moves on the stage. */
export interface Stream {
  /** Whose flow it shows, by the id in the state of the core. */
  flow: string
  medium: 'air' | 'water'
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
  /** The flow whose start is as warm as the end of this one: the air that leaves the room. */
  endsAs?: string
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

/** A smaller share of the usual speed than this is a leak that nobody would see. */
const LEAST = 0.01

/** How a stream moves when so many litres a second pass it. It never moves without a flow. */
export function lookOf({ medium, area }: Pick<Stream, 'medium' | 'area'>, litres: number): Look {
  const { usual, shown } = MOTION[medium]
  const velocity = litres / 1000 / area
  const share = Math.abs(velocity) / usual
  if (share < LEAST) return { speed: 0, strength: 0 }
  return { speed: velocity * shown, strength: Math.min(1, 0.35 + 0.65 * share) }
}

/** The colours at the start and the end of a stream. They are written to `start` and `end`. */
export function colourStream(
  { medium, endsAs }: Pick<Stream, 'medium' | 'endsAs'>,
  flow: Flow,
  flows: ReadonlyMap<string, Flow>,
  start: Color,
  end: Color,
): void {
  colourOf(medium, flow.start, start)
  const last = endsAs === undefined ? undefined : flows.get(endsAs)
  colourOf(medium, last ? last.start : flow.end, end)
}

const circle = (radius: number) => Math.PI * radius ** 2

const ofWay = (flow: string, way: Way, area = circle(way.radius)): Stream => ({
  flow,
  medium: way.medium,
  route: way.route,
  bend: way.bend,
  radius: way.radius,
  isFull: !way.isOpen,
  spreads: 'evenly',
  area,
})

type RoomSize = Pick<Room, 'id' | 'position' | 'size'>

/**
 * All streams of a building: through each duct, each pipe and each part of the equipment, and on
 * from the ducts through the rooms and outdoors.
 */
export function streamsOf(
  connections: ReadonlyMap<string, ConnectionWay>,
  parts: ReadonlyMap<string, Way>,
  rooms: readonly RoomSize[],
): Stream[] {
  const ducts = [...connections].flatMap(([flow, way]) =>
    way.opening ? [{ flow, radius: way.radius, opening: way.opening }] : [],
  )
  return [
    ...[...connections].map(([flow, way]) => ofWay(flow, way)),
    ...[...parts].map(([flow, way]) => ofWay(flow, way)),
    ...rooms.flatMap((room) =>
      throughRoom(
        room,
        ducts.filter(({ opening }) => opening.room === room.id),
      ),
    ),
    ...ducts.filter(({ opening }) => opening.room === null).map(outdoors),
  ]
}

interface DuctEnd {
  flow: string
  radius: number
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
function outdoors({ flow, radius, opening: { at, towards, isOutlet } }: DuctEnd): Stream {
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
    area: circle(radius) * 1.5,
  }
}

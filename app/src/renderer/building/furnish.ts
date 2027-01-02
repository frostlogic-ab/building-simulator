import { Group } from 'three/webgpu'
import { Crowd } from '../people/crowd'
import type { Footprint } from '../people/floor'
import type { RoomForPeople, RoomPlace } from '../people/room'
import type { Place } from '../people/round'
import type { Materials } from '../scene/materials'
import { ANKLES, Furnishing, HEAD, lamp, type Lights, numbers } from './furniture'
import type { GoodsPiece } from './goods'
import { BELOW_BEAMS } from './hall'
import { type Block, type ExteriorPlan, type RoomPlan, VIEW_SIDES, type WallPlan } from './plan'
import { FURNITURE_SETS } from './rooms'
import { besideOf, type Space } from './rooms/set'
import { HALL_HEIGHT } from './shell'
import { hangingSign, TOWARDS } from './signs'
import { railLamp } from './store-furniture'

/** What stands and hangs in the rooms of one floor. */
export interface Furnished {
  furniture: Group
  /** The small things that nobody misses from far away. */
  details: Group
  /** The lamps and the screens: everything that gives light. */
  lights: Group
  /** The same for each room, by its id. */
  lightsIn: ReadonlyMap<string, Lights>
  /** The packages on the shelves, with more and with fewer details. */
  goods: { object: Group; pieces: readonly GoodsPiece[]; all: Group }
  /** Nobody is there until it is told how many. */
  crowd: Crowd
}

/** What is free along a wall, to stand something against it. */
type Wall = 'left' | 'right'

/** From furniture to a door or to equipment. */
const GAP = 0.15
const STEP = 0.25
/** Free around the middle of a door, for whoever comes through it. */
const AT_DOOR = 0.9
/** So little may a piece be larger than the room that is left for it. */
const SLACK = 0.05
/** What hangs higher than this above the floor leaves room for furniture, in metres. */
const STANDS_BELOW = 1

/**
 * Furnishes the rooms by their use. All of them are drawn together, so that many desks cost little.
 * Nothing stands in `stairs`, and what goes against a wall keeps clear of `equipment`. A room with a
 * use that has no set gets only lamps. People find a place in all of them.
 */
export function furnish(
  rooms: readonly RoomPlan[],
  stairs: readonly Block[],
  equipment: readonly Block[],
  materials: Materials,
  exterior?: ExteriorPlan,
): Furnished {
  const furnishing = new Furnishing()
  const forPeople = rooms.map((room): RoomForPeople => {
    const set = FURNITURE_SETS[room.use]
    furnishing.begin(room.id, room.inside.from[1])
    const isUnderBeams =
      Boolean(exterior?.roof.beams) &&
      room.below === null &&
      room.inside.to[1] - room.inside.from[1] > HALL_HEIGHT
    if (isUnderBeams) hangRails(furnishing, room)
    else hangLamps(furnishing, room, stairs)
    for (const sign of exterior?.signs ?? []) {
      const { text, at, faces, width, ceiling } = sign
      if (ceiling === null || !contains(room.inside, at)) continue
      furnishing.put(hangingSign(text, width, ceiling - at[1]), { at, turn: TOWARDS[faces] })
    }
    const visits: Place[] = []
    const places = set?.furnish(spaceIn(room, furnishing, stairs, equipment, visits)) ?? []
    return describeForPeople(room, stairs, furnishing.footprintsIn(room.id), places, visits)
  })
  const { furniture, details, lights: lightsIn, goods } = furnishing.build(materials)
  const lights = new Group()
  for (const { lamps, screens } of lightsIn.values()) lights.add(lamps, screens)
  const crowd = new Crowd(forPeople, inTheWay(rooms, equipment), materials)
  return { furniture, details, lights, lightsIn, goods, crowd }
}

const contains = ({ from, to }: Block, at: Block['from']): boolean =>
  ([0, 1, 2] as const).every((axis) => at[axis] > from[axis] && at[axis] < to[axis])

function describeForPeople(
  { id, name, inside }: RoomPlan,
  stairs: readonly Block[],
  furniture: readonly Footprint[],
  places: readonly RoomPlace[],
  visits: readonly Place[],
): RoomForPeople {
  const area = areaOf(besideOf(inside, stairs))
  const [width, depth] = [inside.to[0] - inside.from[0], inside.to[2] - inside.from[2]]
  // As many as the core allows.
  const most = Math.ceil(width * depth)
  return { id, name, most, height: inside.from[1], area, furniture, places, visits }
}

const areaOf = ({ from, to }: Block): Footprint => ({
  from: [from[0], from[2]],
  to: [to[0], to[2]],
})

/** The equipment that people on this floor must walk around, and not over or under. */
export function inTheWay(
  rooms: readonly Pick<RoomPlan, 'inside'>[],
  equipment: readonly Block[],
): Footprint[] {
  const floor = rooms[0]?.inside.from[1] ?? 0
  return equipment
    .filter(({ from, to }) => from[1] < floor + HEAD && to[1] > floor + ANKLES)
    .map(areaOf)
}

function spaceIn(
  room: RoomPlan,
  furnishing: Furnishing,
  stairs: readonly Block[],
  equipment: readonly Block[],
  visits: Place[],
): Space {
  const { from, to } = besideOf(room.inside, stairs)
  const [floor, ceiling] = [from[1], to[1]]
  const taken: Record<Wall, [number, number][]> = {
    left: takenAt(room, 'left', equipment),
    right: takenAt(room, 'right', equipment),
  }
  const doors = doorsIn(room).map(([x, z]) => [x - from[0], z - from[2]] as const)
  const isFree: Space['isFree'] = (x, z, width, depth) => {
    const [left, back] = [from[0] + x - width / 2, from[2] + z - depth / 2]
    return equipment
      .filter((it) => it.from[1] < floor + STANDS_BELOW && it.to[1] > floor)
      .filter((it) => it.from[0] < left + width && it.to[0] > left)
      .every((it) => it.from[2] >= back + depth || it.to[2] <= back)
  }
  const put: Space['put'] = (piece, x, z, turn = 0, size = 1) => {
    furnishing.put(piece, { at: [from[0] + x, floor, from[2] + z], turn, size })
  }
  return {
    from,
    to,
    width: to[0] - from[0],
    depth: to[2] - from[2],
    floor,
    ceiling,
    random: numbers(7),
    furnishing,
    put,
    hang: (piece, x, z) => {
      furnishing.put(piece, { at: [from[0] + x, ceiling, from[2] + z] })
    },
    putAtWall: (piece, wall, width, depth) => {
      const start = freePlace(taken[wall], from[2] + 0.4, to[2] - 0.4, width)
      if (start === undefined) return undefined
      taken[wall].push([start, start + width])
      const isLeft = wall === 'left'
      const x = isLeft ? depth / 2 + 0.02 : to[0] - from[0] - depth / 2 - 0.02
      const z = start + width / 2 - from[2]
      put(piece, x, z, isLeft ? Math.PI / 2 : -Math.PI / 2)
      return { x, z }
    },
    isFree,
    isClear: (x, z, width, depth) =>
      Math.min(x - width / 2, to[0] - from[0] - x - width / 2) > -SLACK &&
      Math.min(z - depth / 2, to[2] - from[2] - z - depth / 2) > -SLACK &&
      isFree(x, z, width, depth) &&
      doors.every(
        ([a, b]) => Math.abs(a - x) > width / 2 + AT_DOOR || Math.abs(b - z) > depth / 2 + AT_DOOR,
      ),
    entrance: entranceOf(room, from),
    goodsDoor: goodsDoorOf(room, from),
    seat: (x, z, turn, pose) => ({ at: [from[0] + x, from[2] + z], turn, pose }),
    visit: (x, z, turn, pose = 'standing') => {
      visits.push({ at: [from[0] + x, from[2] + z], turn, pose })
    },
  }
}

/** The middle of each door of a room, on the floor. */
const doorsIn = ({ inside, doors }: RoomPlan): [x: number, z: number][] =>
  VIEW_SIDES.flatMap((side): [number, number][] => {
    const door = doors[side]
    if (!door) return []
    const middle = (door.from + door.to) / 2
    if (side === 'left') return [[inside.from[0], middle]]
    if (side === 'right') return [[inside.to[0], middle]]
    return [[middle, side === 'back' ? inside.from[2] : inside.to[2]]]
  })

/** The doors into the building in a side wall of this room, from its left and its back. */
function entranceOf({ inside, walls }: RoomPlan, from: Block['from']): Space['entrance'] {
  const opening = (wall: WallPlan | null) => wall?.openings.find((it) => it.isEntrance)
  for (const side of ['left', 'right'] as const) {
    const doors = opening(walls[side])
    if (!doors) continue
    const x = side === 'left' ? 0 : inside.to[0] - from[0]
    return { x, z: (doors.from + doors.to) / 2 - from[2], width: doors.to - doors.from }
  }
  return null
}

function goodsDoorOf({ walls }: RoomPlan, from: Block['from']): number | null {
  const door = walls.right?.openings.find((it) => it.isGoodsDoor)
  return door ? (door.from + door.to) / 2 - from[2] : null
}

/** The parts of a wall that have a door or equipment close to them, along z. */
function takenAt(
  { inside, doors }: RoomPlan,
  wall: Wall,
  equipment: readonly Block[],
): [number, number][] {
  const at = wall === 'left' ? inside.from[0] : inside.to[0]
  const door = doors[wall]
  return [
    ...(door ? [[door.from, door.to] as [number, number]] : []),
    ...equipment
      .filter(({ from, to }) => from[1] < inside.to[1] && to[1] > inside.from[1])
      .filter(({ from, to }) => to[2] > inside.from[2] && from[2] < inside.to[2])
      .filter(({ from, to }) => from[0] < at + 0.9 && to[0] > at - 0.9)
      .map(({ from, to }): [number, number] => [from[2], to[2]]),
  ]
}

/** Where so much is free, as far to the back as it can be. */
function freePlace(
  taken: readonly [number, number][],
  from: number,
  to: number,
  width: number,
): number | undefined {
  for (let start = from; start + width <= to; start += STEP) {
    if (taken.every(([a, b]) => start + width + GAP <= a || start >= b + GAP)) return start
  }
  return undefined
}

/** Lamps on rails below the beams of a hall, in rows from left to right. */
function hangRails(furnishing: Furnishing, { inside: { from, to } }: RoomPlan): void {
  const [width, depth] = [to[0] - from[0], to[2] - from[2]]
  const inRow = Math.max(1, Math.round(width / 4.6))
  const rows = Math.max(1, Math.round(depth / 3))
  const piece = railLamp(width / inRow - 0.2, BELOW_BEAMS)
  for (let row = 0; row < rows; row++) {
    for (let i = 0; i < inRow; i++) {
      const x = from[0] + ((i + 0.5) * width) / inRow
      furnishing.put(piece, { at: [x, to[1], from[2] + ((row + 0.5) * depth) / rows] })
    }
  }
}

/** Rows of long lamps from left to right, about three metres apart. */
function hangLamps(furnishing: Furnishing, { inside }: RoomPlan, stairs: readonly Block[]): void {
  const { from, to } = besideOf(inside, stairs)
  const [width, depth] = [to[0] - from[0], to[2] - from[2]]
  const inRow = Math.max(1, Math.round(width / 4))
  const rows = Math.max(1, Math.round(depth / 3))
  for (let row = 0; row < rows; row++) {
    const z = from[2] + ((row + 0.5) * depth) / rows
    for (let i = 0; i < inRow; i++) {
      const x = from[0] + ((i + 0.5) * width) / inRow
      furnishing.put(lamp((width / inRow) * 0.72), { at: [x, to[1], z] })
    }
  }
}

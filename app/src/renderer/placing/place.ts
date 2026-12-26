import type { Position, Room } from '../../shared/api'
import type { EquipmentType } from '../equipment/type'

/** Where a piece of equipment stands, as in the building file. */
export interface Place {
  /** The id of the room. */
  readonly room: string
  readonly position: Position
  readonly rotation_deg: number
}

/** A place, or why there is none, for the user. */
export type Found = { readonly place: Place } | { readonly refusal: string }

/** The box around a piece of equipment, before it is turned, as `look` in its equipment.json. */
export interface Footprint {
  readonly width_m: number
  readonly depth_m: number
  /** How high above the floor it hangs. It stands on the floor without this. */
  readonly above_m?: number
  /** How far below the ceiling its underside hangs. The height of the room then decides where it is. */
  readonly under_ceiling_m?: number
}

/** The footprint of a type of equipment, from the `look` in its equipment.json. */
export const footprintOf = ({
  size,
  above_floor_m: above = 0,
  below_ceiling_m: below,
}: EquipmentType['look']): Footprint => ({
  width_m: size.width_m,
  depth_m: size.depth_m,
  above_m: above,
  ...(below !== undefined && { under_ceiling_m: below + size.height_m }),
})

/** A point on the ground, in the coordinates of the building file: x to the east, y to the north. */
interface Ground {
  readonly x: number
  readonly y: number
}

/** A line in the coordinates of the building file, where z is up. */
export interface Line {
  readonly from: readonly [x: number, y: number, z: number]
  readonly towards: readonly [x: number, y: number, z: number]
}

/** Closer to a wall than this, equipment gets its back against it, in metres. */
const NEAR_WALL = 0.5
/** What is left free between the wall and the equipment. */
const GAP = 0.03
/** So far outside a room, the pointer is on its wall. */
const WALL = 0.45

const NO_FLOOR = 'Point at the floor of a room'
const IN_WALL = 'There is a wall here. Point at the floor of a room'

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value))
const rounded = (metres: number) => Math.round(metres * 100) / 100 + 0
/** So that nothing gets into the ceiling. What is only a sum of decimals away stays. */
const roundedDown = (metres: number) => Math.floor(metres * 100 + 1e-6) / 100 + 0

/** The rooms whose floor the line meets from above, with where that is, the nearest first. */
function floorsUnder({ from, towards }: Line, rooms: readonly Room[]) {
  const [dx, dy, dz] = towards
  if (dz >= 0) return []
  return rooms
    .map((room) => {
      const along = (room.position.z_m - from[2]) / dz
      return { room, along, at: { x: from[0] + dx * along, y: from[1] + dy * along } }
    })
    .filter(({ along }) => along > 0)
    .sort((a, b) => a.along - b.along)
}

/** How far a point is outside a room. It is 0 in the room. */
function outside({ position, size }: Room, { x, y }: Ground): number {
  const east = x - position.x_m
  const north = y - position.y_m
  return Math.max(-east, east - size.width_m, -north, north - size.depth_m, 0)
}

/**
 * Where equipment would stand when the user points along `line`. It looks towards `front`, in
 * degrees as in the building file, or away from a wall that is close.
 */
export function placeAlong(
  line: Line,
  rooms: readonly Room[],
  footprint: Footprint,
  front: number,
): Found {
  const floors = floorsUnder(line, rooms)
  const hit = floors.find(({ room, at }) => outside(room, at) === 0)
  if (hit) return placeIn(hit.room, hit.at, footprint, front)
  const isInWall = floors.some(({ room, at }) => outside(room, at) < WALL)
  return { refusal: isInWall ? IN_WALL : NO_FLOOR }
}

/**
 * Where equipment stands when it is put at this point of a room. All of it is between the walls.
 * `holds` says which walls can draw it to them, by the way that it would look from there.
 */
export function placeIn(
  { id, position: corner, size }: Room,
  at: Ground,
  { width_m: width, depth_m: depth, above_m: above = 0, under_ceiling_m: below }: Footprint,
  front: number,
  holds: (turn: number) => boolean = () => true,
): Found {
  const east = at.x - corner.x_m
  const north = at.y - corner.y_m
  if (east < 0 || north < 0 || east > size.width_m || north > size.depth_m) {
    return { refusal: IN_WALL }
  }
  const facing = (((Math.round(front / 90) % 4) + 4) % 4) * 90
  // The distance to each wall, and the way to look from there. The one on the side of the user is cut
  // open, so with its back there it would hide its front.
  const walls = [
    { away: size.depth_m - north, turn: 0 },
    { away: east, turn: 90 },
    { away: north, turn: 180 },
    { away: size.width_m - east, turn: 270 },
  ].filter(({ away, turn }) => away < NEAR_WALL && turn !== (facing + 180) % 360 && holds(turn))
  const nearest = walls.toSorted((a, b) => a.away - b.away)[0]
  const isNear = nearest !== undefined
  const turn = nearest?.turn ?? facing
  const isAcross = turn % 180 !== 0
  const reachEast = (isAcross ? depth : width) / 2 + GAP
  const reachNorth = (isAcross ? width : depth) / 2 + GAP
  if (2 * reachEast > size.width_m || 2 * reachNorth > size.depth_m) {
    return { refusal: 'It does not fit in this room' }
  }
  let x = clamp(east, reachEast, size.width_m - reachEast)
  let y = clamp(north, reachNorth, size.depth_m - reachNorth)
  if (isNear) {
    if (turn === 0) y = size.depth_m - reachNorth
    else if (turn === 180) y = reachNorth
    else if (turn === 90) x = reachEast
    else x = size.width_m - reachEast
  }
  return {
    place: {
      room: id,
      position: {
        x_m: rounded(corner.x_m + x),
        y_m: rounded(corner.y_m + y),
        z_m:
          below === undefined
            ? rounded(corner.z_m + above)
            : roundedDown(corner.z_m + size.height_m - below),
      },
      rotation_deg: turn,
    },
  }
}

/** Which way it is from each wall into the room, by the way that equipment looks from there. */
const INTO_ROOM: Readonly<Record<number, Ground>> = {
  0: { x: 0, y: -1 },
  90: { x: 1, y: 0 },
  180: { x: 0, y: 1 },
  270: { x: -1, y: 0 },
}

/**
 * Where equipment goes from `place` with one step of an arrow key, in metres to the east and to the
 * north. A step is shorter than the distance from which a wall draws equipment to it. So a wall only
 * does that when the step goes towards it, or keeps what stands against it already.
 */
export function placeAfterStep(
  room: Room,
  { position, rotation_deg: turned }: Place,
  step: Ground,
  footprint: Footprint,
  front: number,
): Found {
  const { x_m: x, y_m: y } = position
  const { position: corner, size } = room
  const away: Readonly<Record<number, number>> = {
    0: corner.y_m + size.depth_m - y,
    90: x - corner.x_m,
    180: y - corner.y_m,
    270: corner.x_m + size.width_m - x,
  }
  const holds = (turn: number) => {
    const into = INTO_ROOM[turn] ?? { x: 0, y: 0 }
    const along = step.x * into.x + step.y * into.y
    // Not exactly 0, because the step comes from an angle.
    if (Math.abs(along) > 1e-6) return along < 0
    return turned === turn && (away[turn] ?? Infinity) < footprint.depth_m / 2 + GAP + 0.01
  }
  return placeIn(room, { x: x + step.x, y: y + step.y }, footprint, front, holds)
}

/** The middle of the largest room, to begin with for those who use the keyboard. */
export function firstPlace(rooms: readonly Room[], footprint: Footprint, front: number): Found {
  const area = ({ size }: Room) => size.width_m * size.depth_m
  const [largest] = rooms.toSorted((a, b) => area(b) - area(a))
  if (!largest) return { refusal: 'This building has no rooms' }
  const { position, size } = largest
  const middle = { x: position.x_m + size.width_m / 2, y: position.y_m + size.depth_m / 2 }
  return placeIn(largest, middle, footprint, front)
}

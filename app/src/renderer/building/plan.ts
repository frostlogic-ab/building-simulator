import type { Construction, Model, Position, Room, Side, Sides } from '../../shared/api'
import type { Point } from '../scene/geometry'
import type { MaterialName } from '../scene/materials'

/** A block along the axes, from its lowest corner to its highest one. */
export interface Block {
  from: Point
  to: Point
}

/** The sides of a room as the viewer sees them. The front is the one that is cut open. */
export const VIEW_SIDES = ['front', 'right', 'back', 'left'] as const
export type ViewSide = (typeof VIEW_SIDES)[number]

/** A window. `from` and `to` are along the wall, and `sill` and `head` are heights. */
export interface Opening {
  from: number
  to: number
  sill: number
  head: number
  /** The share of the window that is frame. */
  frameShare: number
}

export interface WallPlan {
  thickness: number
  inside: MaterialName
  /** The other side of the wall. */
  outside: MaterialName
  openings: Opening[]
}

/** A floor or a ceiling. */
export interface SlabPlan {
  thickness: number
  /** What the room sees of it. */
  surface: MaterialName
}

export interface RoomPlan {
  id: string
  name: string
  /** The inside of the room. */
  inside: Block
  /** `null` where the room behind has the same wall and draws it. */
  walls: Record<ViewSide, WallPlan | null>
  floor: SlabPlan
  ceiling: SlabPlan
  /** How many people work here. */
  people: number
}

/**
 * What there is to draw of a building, in metres: x to the right, y up and z towards the viewer.
 * It holds only numbers and names, so two of them can be compared.
 */
export interface Plan {
  /** Quarter turns, counter-clockwise from above, from the plan to the real directions. */
  turns: number
  rooms: RoomPlan[]
  /** The inside of the space for the equipment that stands in no room. */
  plant: Block | null
  /** The whole building with its walls. */
  outline: Block
}

/** The sides in the order in which a quarter turn takes each one to the next. */
const COMPASS = ['south', 'east', 'north', 'west'] as const
type Compass = (typeof COMPASS)[number]

const [COS, SIN] = [
  [1, 0, -1, 0],
  [0, 1, 0, -1],
] as const

/** From the plan to the stage, where x is to the east and z to the south. */
export function toStage([x, y, z]: Point, turns: number): Point {
  const [cos, sin] = [COS[turns] ?? 1, SIN[turns] ?? 0]
  return [x * cos + z * sin, y, z * cos - x * sin]
}

/** A block of the plan on the stage. */
export function blockOnStage({ from, to }: Block, turns: number): Block {
  return around([toStage(from, turns), toStage(to, turns)])
}

/** From the building file, where y is to the north and z up, to the plan. */
function toPlan({ x_m: east, y_m: north, z_m: up }: Position, turns: number): Point {
  return toStage([east, up, -north], (4 - turns) % 4)
}

/** The smallest block with all points in it. */
function around(points: readonly Point[]): Block {
  const along = (axis: 0 | 1 | 2, pick: (...values: number[]) => number) =>
    // Adding zero makes a plain zero of a negative one.
    pick(...points.map((point) => point[axis])) + 0
  return {
    from: [along(0, Math.min), along(1, Math.min), along(2, Math.min)],
    to: [along(0, Math.max), along(1, Math.max), along(2, Math.max)],
  }
}

/** The part of the materials in building files that has a look of its own. */
const LOOKS: readonly [name: RegExp, look: MaterialName][] = [
  [/gypsum|plaster/i, 'wall'],
  [/brick/i, 'brick'],
  [/concrete/i, 'concrete'],
  [/plywood|wood|timber/i, 'plank'],
]

const lookOf = (material: string | undefined, other: MaterialName): MaterialName =>
  LOOKS.find(([name]) => name.test(material ?? ''))?.[1] ?? other

const DEFAULT_THICKNESS = 0.2
/** One person for so many square metres, when the room does not say. */
const AREA_PER_PERSON = 20

/** Works out what to draw of the building in the model. */
export function planOf(model: Model): Plan {
  const turns = COMPASS.indexOf(openSide(model.rooms))
  const constructions = new Map(model.constructions.map((it) => [it.id, it]))
  const frames = new Map(model.window_types.map((it) => [it.id, it.frame.area_share]))
  const rooms = model.rooms.map((room, index) => {
    const before = new Set(model.rooms.slice(0, index).map(({ id }) => id))
    return planRoom(room, turns, before, constructions, frames)
  })
  const outline = around(rooms.flatMap(outlineOf))
  const plant = plantSpace(model, turns, outline)
  return { turns, rooms, plant, outline }
}

/**
 * The side to cut open: the one with the least glass, and of those the one opposite the most
 * glass. The windows are then in the back of the picture, with the light that comes through them.
 */
function openSide(rooms: readonly Room[]): Compass {
  const glass = COMPASS.map((side) =>
    rooms
      .flatMap(({ sides }) => (sides[side].faces === 'outdoor' ? (sides[side].windows ?? []) : []))
      .reduce((area, window) => area + window.width_m * window.height_m, 0),
  )
  const worth = COMPASS.map((_, i) => (glass[(i + 2) % 4] ?? 0) - 10 * (glass[i] ?? 0))
  return COMPASS[worth.indexOf(Math.max(...worth))] ?? 'south'
}

function planRoom(
  room: Room,
  turns: number,
  before: ReadonlySet<string>,
  constructions: ReadonlyMap<string, Construction>,
  frames: ReadonlyMap<string, number>,
): RoomPlan {
  const { position: at, size, sides, settings } = room
  const inside = around([
    toPlan(at, turns),
    toPlan(
      { x_m: at.x_m + size.width_m, y_m: at.y_m + size.depth_m, z_m: at.z_m + size.height_m },
      turns,
    ),
  ])
  const thicknessOf = (side: Side) =>
    constructions
      .get(side.construction)
      ?.layers.reduce((sum, layer) => sum + layer.thickness_m, 0) ?? DEFAULT_THICKNESS

  const wall = (view: ViewSide): WallPlan | null => {
    const compass = COMPASS[(VIEW_SIDES.indexOf(view) + turns) % 4] ?? 'south'
    const side = sides[compass]
    if (typeof side.faces === 'object' && before.has(side.faces.room)) return null
    const layers = constructions.get(side.construction)?.layers ?? []
    return {
      thickness: thicknessOf(side),
      inside: lookOf(layers.at(0)?.material, 'wall'),
      outside: lookOf(layers.at(-1)?.material, 'wall'),
      openings: openings(room, compass, view, turns, frames),
    }
  }
  const slab = (name: keyof Sides, other: MaterialName): SlabPlan => ({
    thickness: thicknessOf(sides[name]),
    surface: lookOf(constructions.get(sides[name].construction)?.layers[0]?.material, other),
  })

  const floor = slab('floor', 'screed')
  const perPerson = settings['area-per-person']?.value
  const area = size.width_m * size.depth_m
  return {
    id: room.id,
    name: room.name,
    inside,
    walls: { front: wall('front'), right: wall('right'), back: wall('back'), left: wall('left') },
    // Wood is boards on a wall and parquet on a floor.
    floor: floor.surface === 'plank' ? { ...floor, surface: 'oak' } : floor,
    ceiling: slab('ceiling', 'wall'),
    people: Math.round(area / (typeof perPerson === 'number' ? perPerson : AREA_PER_PERSON)),
  }
}

function openings(
  { position: at, size, sides }: Room,
  compass: Compass,
  view: ViewSide,
  turns: number,
  frames: ReadonlyMap<string, number>,
): Opening[] {
  const axis = view === 'front' || view === 'back' ? 0 : 2
  return (sides[compass].windows ?? []).map((window) => {
    const ends = [window.offset_m, window.offset_m + window.width_m].map((offset) => {
      const alongNorth = compass === 'east' || compass === 'west'
      const end = {
        x_m: at.x_m + (alongNorth ? (compass === 'east' ? size.width_m : 0) : offset),
        y_m: at.y_m + (alongNorth ? offset : compass === 'north' ? size.depth_m : 0),
        z_m: at.z_m,
      }
      return toPlan(end, turns)[axis]
    })
    const sill = at.z_m + window.sill_m
    return {
      from: Math.min(...ends),
      to: Math.max(...ends),
      sill,
      head: sill + window.height_m,
      frameShare: frames.get(window.window_type) ?? 0.2,
    }
  })
}

/** The corners of a room with its walls, floor and ceiling. */
function outlineOf({ inside: { from, to }, walls, floor, ceiling }: RoomPlan): [Point, Point] {
  const wall = (side: ViewSide) => walls[side]?.thickness ?? 0
  return [
    [from[0] - wall('left'), from[1] - floor.thickness, from[2] - wall('back')],
    [to[0] + wall('right'), to[1] + ceiling.thickness, to[2] + wall('front')],
  ]
}

/** The least room around the middle of a piece of equipment, for itself and for who works on it. */
const AROUND_EQUIPMENT = 2
export const PLANT_HEIGHT = 2.8
export const PLANT_WALL = 0.16

/**
 * The building file has no room for this equipment, only where it stands. So the space is as large
 * as the equipment needs, and stands on the roof or beside the building, wherever that is.
 */
function plantSpace({ equipment }: Model, turns: number, outline: Block): Block | null {
  const places = equipment
    .filter(({ room }) => room === undefined)
    .map(({ position }) => toPlan(position, turns))
  if (places.length === 0) return null
  const { from, to } = around(places)
  const space: { from: [number, number, number]; to: [number, number, number] } = {
    from: [from[0] - AROUND_EQUIPMENT, from[1], from[2] - AROUND_EQUIPMENT],
    to: [to[0] + AROUND_EQUIPMENT, from[1] + PLANT_HEIGHT, to[2] + AROUND_EQUIPMENT],
  }
  const isAbove = from[1] >= outline.to[1] - 0.05
  for (const axis of [0, 2] as const) {
    const [low, high] = [outline.from[axis], outline.to[axis]]
    if (isAbove) {
      // It may not reach over the edge of the roof.
      space.from[axis] = Math.max(space.from[axis], low + PLANT_WALL)
      space.to[axis] = Math.min(space.to[axis], high - PLANT_WALL)
    } else if (from[axis] > high) {
      space.from[axis] = Math.max(space.from[axis], high + PLANT_WALL)
    } else if (to[axis] < low) {
      space.to[axis] = Math.min(space.to[axis], low - PLANT_WALL)
    }
  }
  return space
}

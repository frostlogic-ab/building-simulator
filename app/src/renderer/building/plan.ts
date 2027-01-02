import type {
  Construction,
  Entrance,
  Equipment,
  Model,
  Position,
  RoofCover,
  RoofShape,
  Room,
  Shell,
  Side,
  Sides,
  Sign,
  Surroundings,
  WallCover,
} from '../../shared/api'
import { describedIn } from '../equipment/library'
import { asWideAs } from '../equipment/type'
import type { Point } from '../scene/geometry'
import type { MaterialName } from '../scene/materials'
import { besideOf } from './rooms/set'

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
  /** Whether it is the doors into the building, or the door where the goods come in. */
  isEntrance?: boolean
  isGoodsDoor?: boolean
}

/** `from` and `to` are along the wall, and `head` is a height. It begins at the floor. */
export interface Door {
  from: number
  to: number
  head: number
}

export interface WallPlan {
  thickness: number
  /** Whether the outdoors or the ground is behind it. */
  isOuter: boolean
  /** Whether it is seen from outside, so that what covers the building is on it. */
  isFacade: boolean
  /** Whether another room of the file is behind it. Such a wall is never opened. */
  isBetweenRooms: boolean
  inside: MaterialName
  /** The other side of the wall. */
  outside: MaterialName
  openings: Opening[]
  door: Door | null
  /** Whether there is only air between the two rooms, so that no wall is drawn. */
  isOpen?: true
  /** Where the outside of it begins to be seen, above the roof of a lower room behind it. */
  seenAbove?: number
  /** What is on it there. */
  cover?: MaterialName
}

/** A floor or a ceiling. */
export interface SlabPlan {
  thickness: number
  /** What the room sees of it. */
  surface: MaterialName
}

/** Something with a floor, a ceiling and walls. */
export interface SpacePlan {
  inside: Block
  /** `null` where the room behind has the same wall and draws it. */
  walls: Record<ViewSide, WallPlan | null>
  floor: SlabPlan
  ceiling: SlabPlan
  /** The floor of what is above it. `null` where the roof or the ground is. */
  below: number | null
}

export interface RoomPlan extends SpacePlan {
  id: string
  name: string
  /** What it is for, which decides its furniture. */
  use: string
  /** Its place in the floors of the plan. */
  level: number
  /** Whether another room on its floor hides it from the front. */
  isBehind: boolean
  /** The sides without a wall, where it is a part of a hall. */
  openSides: ViewSide[]
  /** The doors in its walls, also in those that the room behind draws. */
  doors: Partial<Record<ViewSide, Door>>
}

/** The doors into the building. `from` and `to` are along its side, and `at` is its outside. */
export interface EntrancePlan {
  side: ViewSide
  from: number
  to: number
  at: number
}

/** A word on a board. It is four times as wide as it is high. */
export interface SignPlan {
  text: string
  /** Its middle. */
  at: Point
  faces: ViewSide
  width: number
  /** The ceiling of the room in which it hangs. `null` for one outside, which gives light. */
  ceiling: number | null
}

/** How the building looks from outside, and what is around it. */
export interface ExteriorPlan {
  /** Whether the open side is closed with glass, in place of its walls. */
  isFrontGlazed: boolean
  /** Whether only the rooms with windows there have such a front, from the floor up. */
  hasShopWindow: boolean
  roof: {
    shape: RoofShape
    cover: MaterialName
    parapet: number
    /** The wood that carries the roof of a high room. `open` is how far the roof is taken away. */
    beams: { spacing: number; open: number } | null
  }
  entrance: EntrancePlan | null
  goodsDoor: EntrancePlan | null
  signs: SignPlan[]
  /** On which side of the picture the car park of the surroundings is. */
  carParkSide: ViewSide | null
  surroundings: Surroundings
}

/** Whether a lorry stands at the goods door. Nothing can stand in front of the side that is cut open. */
export const hasLorry = ({ goodsDoor, surroundings }: ExteriorPlan): boolean =>
  surroundings.lorry === true && goodsDoor !== null && goodsDoor.side !== 'front'

/** One floor of the building, with all rooms on it. */
export interface FloorPlan {
  name: string
  /** The height that people walk on. */
  base: number
  /** The height of the highest ceiling. */
  top: number
}

/** The ground outside is at this height in every building file. */
export const GROUND = 0

/**
 * What there is to draw of a building, in metres: x to the right, y up and z towards the viewer.
 * It holds only numbers and names, so two of them can be compared.
 */
export interface Plan {
  /** Quarter turns, counter-clockwise from above, from the plan to the real directions. */
  turns: number
  /** From the lowest one to the highest one. */
  floors: FloorPlan[]
  rooms: RoomPlan[]
  /** What must be under a room above the ground, and that the file does not describe. */
  hollows: SpacePlan[]
  /** The outside of each core with stairs. */
  stairs: Block[]
  /** What stands so high above the roof that it needs a mast: where it begins, and its top. */
  masts: { from: Point; to: Point }[]
  /** The inside of the space for the equipment that stands in no room. */
  plant: Block | null
  /** The whole building with its walls. */
  outline: Block
  exterior: ExteriorPlan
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

/** From the stage to the plan. */
export const fromStage = (at: Point, turns: number): Point => toStage(at, (4 - turns) % 4)

/** From the building file, where y is to the north and z up, to the plan. */
function toPlan({ x_m: east, y_m: north, z_m: up }: Position, turns: number): Point {
  return fromStage([east, up, -north], turns)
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

/** Where the building stands, with a plant space beside it. */
export function siteOf({ outline, plant }: Plan): Block {
  if (!plant) return outline
  const { from, to } = plant
  return around([
    outline.from,
    outline.to,
    [from[0] - PLANT_WALL, from[1], from[2] - PLANT_WALL],
    [to[0] + PLANT_WALL, to[1], to[2] + PLANT_WALL],
  ])
}

/** The part of the materials in building files that has a look of its own. */
const LOOKS: readonly [name: RegExp, look: MaterialName][] = [
  [/gypsum|plaster/i, 'wall'],
  [/brick/i, 'brick'],
  [/concrete/i, 'concrete'],
  [/plywood|wood|timber/i, 'plank'],
  [/sheet steel/i, 'coldPanel'],
]

/** A side of nothing but air is no wall: two rooms are parts of one hall. */
const IS_AIR = /^air$/i

/** A thin layer of tiles is only in the name of a floor. */
const IS_TILED = /tile/i

/** The ground is no part of a wall, even where the file has it as a layer. */
const IS_GROUND = /soil|ground|earth/i

const lookOf = (material: string | undefined, other: MaterialName): MaterialName =>
  LOOKS.find(([name]) => name.test(material ?? ''))?.[1] ?? other

const WALL_COVERS: Readonly<Record<WallCover, MaterialName>> = {
  brick: 'brick',
  concrete: 'concrete',
  plank: 'plank',
  plaster: 'plaster',
  'sheet-metal': 'sheetMetal',
}
const ROOF_COVERS: Readonly<Record<RoofCover, MaterialName>> = {
  gravel: 'gravel',
  sedum: 'sedum',
  'sheet-metal': 'sheetMetal',
}

/** What the core takes when the building file does not say. */
const USUAL_SHELL: Shell = {
  front: 'walls',
  roof: { shape: 'flat', cover: 'gravel', parapet_m: 0.3 },
}
const USUAL_SURROUNDINGS: Surroundings = {
  trees: 'mixed',
  street_lamps: false,
  backdrop: 'open',
  services: [],
}

const DEFAULT_THICKNESS = 0.2

/** What the plan of a building needs of its model. */
export type Planned = Pick<
  Model,
  | 'rooms'
  | 'constructions'
  | 'window_types'
  | 'stairs'
  | 'equipment'
  | 'connections'
  | 'own_equipment_types'
  | 'shell'
  | 'surroundings'
>

/** Works out what to draw of the building in the model. */
export function planOf(model: Planned): Plan {
  const turns = COMPASS.indexOf(openSide(model.rooms))
  const { shell = USUAL_SHELL, surroundings = USUAL_SURROUNDINGS } = model
  const constructions = new Map(model.constructions.map((it) => [it.id, it]))
  const frames = new Map(model.window_types.map((it) => [it.id, it.frame.area_share]))
  const floors = floorsOf(model.rooms)
  const planned = model.rooms.map((room, index) => {
    const before = new Set(model.rooms.slice(0, index).map(({ id }) => id))
    const cover = shell.wall && WALL_COVERS[shell.wall]
    const coverOf = (side: Compass) => (isInFront(room, side, model.rooms) ? cover : undefined)
    return planRoom(room, turns, before, constructions, frames, floors, coverOf)
  })
  coverAbove(planned, shell.wall && WALL_COVERS[shell.wall])
  addDoors(planned, model, turns)
  const front = COMPASS[turns] ?? 'south'
  const rooms = planned.map((room, i) => ({
    ...room,
    below: floorAbove(room, planned),
    isBehind: model.rooms[i] !== undefined && !isInFront(model.rooms[i], front, model.rooms),
  }))
  const hollows = rooms.flatMap((room) => hollowUnder(room, rooms))
  const stairs = (model.stairs ?? []).map(({ position, size }) => blockOf(position, size, turns))
  const outline = around([...rooms, ...hollows].flatMap(outlineOf))
  const plant = plantSpace(model, turns, outline)
  const masts = mastsOf(model, turns, rooms)
  const doorsIn = (it: Entrance | null | undefined, kind: 'isEntrance' | 'isGoodsDoor') =>
    it ? addEntrance(it, kind, model.rooms, turns, [...rooms, ...hollows]) : null
  const entrance = doorsIn(shell.entrance, 'isEntrance')
  const goodsDoor = doorsIn(shell.goods_door, 'isGoodsDoor')
  const { beams } = shell.roof
  // Equipment can only stand on a flat roof.
  const isInUse =
    masts.some(({ from }) => from[1] > GROUND) || (plant?.from[1] ?? GROUND) > GROUND + 1
  const exterior: ExteriorPlan = {
    isFrontGlazed: shell.front === 'glazed',
    hasShopWindow: shell.front === 'shop-window',
    roof: {
      shape: isInUse ? 'flat' : shell.roof.shape,
      cover: ROOF_COVERS[shell.roof.cover],
      parapet: shell.roof.parapet_m,
      beams: beams ? { spacing: beams.spacing_m, open: beams.open_m } : null,
    },
    entrance,
    goodsDoor,
    signs: (shell.signs ?? []).map((sign) => planSign(sign, turns, rooms)),
    carParkSide: surroundings.car_park ? viewOf(surroundings.car_park.side, turns) : null,
    surroundings: { ...surroundings, services: servicesOf(surroundings, model) },
  }
  return { turns, floors, rooms, hollows, stairs, masts, plant, outline, exterior }
}

function planSign(
  { text, position, faces, width_m: width }: Sign,
  turns: number,
  rooms: readonly RoomPlan[],
): SignPlan {
  const at = toPlan(position, turns)
  const isIn = ({ from, to }: Block) =>
    ([0, 1, 2] as const).every((i) => at[i] > from[i] && at[i] < to[i])
  const room = rooms.find(({ inside }) => isIn(inside))
  return { text, at, faces: viewOf(faces, turns), width, ceiling: room?.inside.to[1] ?? null }
}

/** The walls of a high room are seen from outside above the roof of a lower one beside it. */
function coverAbove(rooms: readonly RoomPlan[], cover: MaterialName | undefined): void {
  for (const { inside, walls } of rooms) {
    for (const side of VIEW_SIDES) {
      const wall = walls[side]
      if (!wall || wall.isFacade || wall.isOpen) continue
      const beside = rooms.filter((it) => isBeside(it.inside, inside, side))
      const reached = Math.max(...beside.map((it) => it.inside.to[1] + it.ceiling.thickness))
      if (beside.length === 0 || reached > inside.to[1] - SAME_FLOOR / 2) continue
      wall.seenAbove = reached
      wall.cover = cover ?? wall.outside
    }
  }
}

/** Whether a room begins on the same floor where the other one ends on this side. */
function isBeside(room: Block, other: Block, side: ViewSide): boolean {
  const axis = axisOf(side)
  const across = axis === 0 ? 2 : 0
  const isFar = side === 'front' || side === 'right'
  const gap = isFar ? room.from[across] - other.to[across] : other.from[across] - room.to[across]
  const shared =
    Math.min(room.to[axis], other.to[axis]) - Math.max(room.from[axis], other.from[axis])
  return (
    Math.abs(room.from[1] - other.from[1]) < SAME_FLOOR && gap > -0.1 && gap < 0.5 && shared > 0.1
  )
}

/** What has a part with another name in equipment.json, where it comes in from the street. */
const PART_OF: Partial<Record<Surroundings['services'][number], string>> = { water: 'water-main' }

/** Without the pipes that equipment draws itself, from the ground and with the true water in them. */
const servicesOf = ({ services }: Surroundings, model: Planned): Surroundings['services'] => {
  const bodies = model.equipment.flatMap(({ type }) => describedIn(model, type)?.body ?? [])
  return services.filter(
    (service) => !bodies.some(({ type }) => type === (PART_OF[service] ?? service)),
  )
}

/** Whether a floor at this height is on the ground, and not below it or higher up. */
export const isOnGround = (base: number): boolean => Math.abs(base - GROUND) < SAME_FLOOR / 2

const ENTRANCE_HEIGHT = 2.9
/** The glass over the doors goes up to here in a high hall, or so far below its ceiling. */
const [HALL_GLASS, BELOW_CEILING] = [4.5, 0.7]

/** Puts the doors into the building in the walls on the ground, in place of the windows there. */
function addEntrance(
  { side, offset_m: offset, width_m: width }: Entrance,
  kind: 'isEntrance' | 'isGoodsDoor',
  rooms: readonly Room[],
  turns: number,
  spaces: readonly SpacePlan[],
): EntrancePlan | null {
  // As the core measures it: along all rooms that reach above the ground.
  const above = rooms.filter(({ position, size }) => position.z_m + size.height_m > GROUND)
  const isAlongNorth = side === 'east' || side === 'west'
  const start = Math.min(...above.map(({ position: at }) => (isAlongNorth ? at.y_m : at.x_m)))
  const view = viewOf(side, turns)
  const axis = axisOf(view)
  const ends = [offset, offset + width].map((it) => {
    const along = start + it
    const point = { x_m: isAlongNorth ? 0 : along, y_m: isAlongNorth ? along : 0, z_m: 0 }
    return toPlan(point, turns)[axis]
  })
  const [from, to] = [Math.min(...ends), Math.max(...ends)]
  const isFar = view === 'front' || view === 'right'
  const across = axis === 0 ? 2 : 0
  const beside = spaces.flatMap((space) => {
    const { inside } = space
    const wall = space.walls[view]
    const isThere = inside.from[axis] < to - 0.1 && inside.to[axis] > from + 0.1
    if (!wall?.isFacade || !isOnGround(inside.from[1]) || !isThere) return []
    const at = isFar ? inside.to[across] + wall.thickness : inside.from[across] - wall.thickness
    return [{ inside, wall, at }]
  })
  if (beside.length === 0) return null
  const at = (isFar ? Math.max : Math.min)(...beside.map((it) => it.at))
  for (const { inside, wall, at: own } of beside) {
    if (Math.abs(own - at) > 0.1) continue
    const [low, high] = [Math.max(from, inside.from[axis]), Math.min(to, inside.to[axis])]
    const isBeside = (it: { from: number; to: number }) =>
      it.to < low - 0.05 || it.from > high + 0.05
    if (wall.door && !isBeside(wall.door)) wall.door = null
    const height =
      kind === 'isEntrance'
        ? Math.max(
            ENTRANCE_HEIGHT,
            Math.min(HALL_GLASS, inside.to[1] - inside.from[1] - BELOW_CEILING),
          )
        : ENTRANCE_HEIGHT
    wall.openings = [
      ...wall.openings.filter(isBeside),
      {
        from: low,
        to: high,
        sill: inside.from[1],
        head: Math.min(inside.from[1] + height, inside.to[1] - 0.1),
        frameShare: 0.1,
        [kind]: true,
      },
    ]
  }
  return { side: view, from, to, at }
}

/** Two rooms belong to the same floor when their floors differ by less than this. */
const SAME_FLOOR = 1
/** What is between two floors, when the file does not say. */
const USUAL_SLAB = 0.3

/**
 * The floors of the building, from the heights of its rooms. The first one above the ground is
 * floor 1, also when the file only describes those above it.
 */
export function floorsOf(rooms: readonly Pick<Room, 'position' | 'size'>[]): FloorPlan[] {
  const floors: Omit<FloorPlan, 'name'>[] = []
  for (const { position, size } of rooms.toSorted((a, b) => a.position.z_m - b.position.z_m)) {
    const [base, top] = [position.z_m, position.z_m + size.height_m]
    const last = floors.at(-1)
    if (last && base - last.base < SAME_FLOOR) last.top = Math.max(last.top, top)
    else floors.push({ base, top })
  }
  const underground = floors.filter(({ base }) => base < GROUND - SAME_FLOOR / 2).length
  let [number, reached, height] = [1, GROUND, 0]
  return floors.map((floor, i) => {
    if (i < underground) {
      const depth = underground - i
      return { ...floor, name: depth === 1 ? 'Basement' : `Basement ${String(depth)}` }
    }
    if (height === 0) height = floor.top - floor.base + USUAL_SLAB
    const passed = Math.round((floor.base - reached) / height)
    number += i === underground ? passed : Math.max(1, passed)
    ;[reached, height] = [floor.base, floor.top - floor.base + USUAL_SLAB]
    return { ...floor, name: `Floor ${String(number)}` }
  })
}

/** On which floor something at this height is. What is above them all is one more. */
export function levelAt(floors: readonly FloorPlan[], height: number): number {
  const top = floors.at(-1)?.top ?? 0
  if (height > top) return floors.length
  return Math.max(
    0,
    floors.findLastIndex(({ base }) => base <= height + 0.1),
  )
}

/** How much of the ground under `a` is also under `b`, in m². */
function sharedArea(a: Block, b: Block): number {
  const along = (axis: 0 | 2) =>
    Math.max(0, Math.min(a.to[axis], b.to[axis]) - Math.max(a.from[axis], b.from[axis]))
  return along(0) * along(2)
}

const areaOf = (block: Block) => sharedArea(block, block)

/** The share of a room that must have nothing under it to be worth drawing. */
const LEAST_LEFT = 0.05

function floorAbove({ inside }: SpacePlan, rooms: readonly RoomPlan[]): number | null {
  const above = rooms
    .filter(({ inside: it }) => it.from[1] > inside.from[1] + SAME_FLOOR)
    .filter(({ inside: it }) => sharedArea(it, inside) > 0.05 * areaOf(inside))
    .map(({ inside: it }) => it.from[1])
  return above.length > 0 ? Math.min(...above) : null
}

/**
 * The space from the ground up to a room, where the file has nothing there. Without it, the room
 * would hang in the air. It has the walls and the windows of the room, as most buildings do. Beside
 * rooms that are under a part of it, it is the largest part that is left.
 */
function hollowUnder(room: RoomPlan, rooms: readonly RoomPlan[]): SpacePlan[] {
  const { inside, floor, walls } = room
  const supports = rooms.filter(
    ({ inside: it }) =>
      it.from[1] < inside.from[1] - SAME_FLOOR &&
      it.from[1] > GROUND - SAME_FLOOR / 2 &&
      sharedArea(it, inside) > 0.05 * areaOf(inside),
  )
  const top = inside.from[1] - Math.min(floor.thickness, USUAL_SLAB)
  // Only what is beside each other counts here, so all of them get the height of the room.
  const left = besideOf(
    inside,
    supports.map(({ inside: { from, to } }) => ({
      from: [from[0], inside.from[1], from[2]],
      to: [to[0], inside.to[1], to[2]],
    })),
  )
  if (top < GROUND + SAME_FLOOR || areaOf(left) < LEAST_LEFT * areaOf(inside)) return []
  // It has no inner walls, so it goes on to where the next room begins.
  const isAtEdge = (side: ViewSide) => {
    const end = side === 'front' || side === 'right' ? 'to' : 'from'
    const across = axisOf(side) === 0 ? 2 : 0
    return Math.abs(left[end][across] - inside[end][across]) < 0.01
  }
  const inner = (side: ViewSide) => {
    const wall = walls[side]
    return wall && !wall.isFacade && isAtEdge(side) ? wall.thickness : 0
  }
  const outer = (side: ViewSide): WallPlan | null => {
    const wall = walls[side]
    if (!wall?.isFacade || !isAtEdge(side)) return null
    const down = inside.from[1] - GROUND
    const axis = axisOf(side)
    const openings = wall.openings
      .filter((it) => it.from > left.from[axis] && it.to < left.to[axis])
      .map((it) => ({ ...it, sill: it.sill - down, head: it.head - down }))
      .filter(({ head }) => head < top)
    return { ...wall, openings, door: null }
  }
  return [
    {
      inside: {
        from: [left.from[0] - inner('left'), GROUND, left.from[2] - inner('back')],
        to: [left.to[0] + inner('right'), top, left.to[2] + inner('front')],
      },
      walls: {
        front: outer('front'),
        right: outer('right'),
        back: outer('back'),
        left: outer('left'),
      },
      floor: { thickness: USUAL_SLAB, surface: 'screed' },
      ceiling: { thickness: 0, surface: 'concrete' },
      below: inside.from[1],
    },
  ]
}

const DOOR = { width: 0.95, height: 2.1 }
/** Where a door can be, as a share of the wall from the back, the best place first. */
const DOOR_PLACES = [0.56, 0.36, 0.74, 0.2, 0.88]

const OPPOSITE: Readonly<Record<ViewSide, ViewSide>> = {
  front: 'back',
  right: 'left',
  back: 'front',
  left: 'right',
}

const axisOf = (side: ViewSide): 0 | 2 => (side === 'front' || side === 'back' ? 0 : 2)

/**
 * The file does not say where the doors are. So there is one in each wall between two rooms, and one
 * out of a room that has no such wall, where no equipment hangs.
 */
function addDoors(rooms: readonly RoomPlan[], model: Planned, turns: number): void {
  const equipment = model.equipment.map((it) => toPlan(it.position, turns))
  const put = (
    planned: RoomPlan,
    view: ViewSide,
    wall: WallPlan,
    described?: Door,
  ): Door | null => {
    const door = described ?? doorIn(planned, view, equipment)
    wall.door = door
    if (door) planned.doors[view] = door
    return door
  }
  const between = new Set<string>()
  model.rooms.forEach((room, i) => {
    const planned = rooms[i]
    if (!planned) return
    const sides = VIEW_SIDES.flatMap((view) => {
      const faces = room.sides[compassOf(view, turns)].faces
      const wall = planned.walls[view]
      if (wall?.isOpen) return []
      const canHaveDoor = wall?.isBetweenRooms ?? false
      const isWayOut = wall && !wall.isOuter && view !== 'front'
      return wall && (canHaveDoor || isWayOut) ? [{ view, wall, faces }] : []
    })
    for (const { view, wall, faces } of sides) {
      const next = nextRoom(faces)
      if (next === undefined) continue
      const door = put(
        planned,
        view,
        wall,
        describedDoor(model, room, compassOf(view, turns), turns),
      )
      between.add(room.id)
      between.add(next)
      const neighbour = rooms.find(({ id }) => id === next)
      if (door && neighbour) neighbour.doors[OPPOSITE[view]] = door
    }
    if (between.has(room.id)) return
    const [first] = sides
    if (first) put(planned, first.view, first.wall)
  })
}

/** The side of the picture that looks this way. */
const viewOf = (side: Compass, turns: number): ViewSide =>
  VIEW_SIDES[(COMPASS.indexOf(side) - turns + 4) % 4] ?? 'left'

/** The room on the other side, if there is one in the file. */
const nextRoom = (faces: Side['faces']): string | undefined =>
  typeof faces === 'object' && 'room' in faces ? faces.room : undefined

/** The door that the file has in a wall between two rooms. Only one of them says where it is. */
function describedDoor(model: Planned, room: Room, side: Compass, turns: number): Door | undefined {
  const opposite = COMPASS[(COMPASS.indexOf(side) + 2) % 4] ?? side
  const next = model.rooms.find(({ id }) => id === nextRoom(room.sides[side].faces))
  const door = room.sides[side].doors?.[0] ?? next?.sides[opposite].doors?.[0]
  if (!door) return undefined
  const { position: at } = room
  const isAlongNorth = side === 'east' || side === 'west'
  const ends = [door.offset_m, door.offset_m + door.width_m].map((along) => {
    const point = isAlongNorth
      ? { ...at, x_m: 0, y_m: at.y_m + along }
      : { ...at, x_m: at.x_m + along, y_m: 0 }
    const [x, , z] = toPlan(point, turns)
    // A quarter turn puts what runs to the north along the other axis.
    return isAlongNorth === (turns % 2 === 0) ? z : x
  })
  return { from: Math.min(...ends), to: Math.max(...ends), head: at.z_m + door.height_m }
}

function doorIn({ inside }: RoomPlan, side: ViewSide, equipment: readonly Point[]): Door | null {
  const axis = axisOf(side)
  const across = axis === 0 ? 2 : 0
  const [from, to] = [inside.from[axis], inside.to[axis]]
  const wall = side === 'right' || side === 'front' ? inside.to[across] : inside.from[across]
  if (to - from < DOOR.width + 0.2 || inside.to[1] - inside.from[1] < DOOR.height + 0.1) return null
  const hanging = equipment.filter(
    (at) =>
      Math.abs(at[across] - wall) < 0.4 && at[1] >= inside.from[1] - 0.1 && at[1] < inside.to[1],
  )
  const starts = DOOR_PLACES.map((share) => {
    const middle = from + (to - from) * share
    return Math.min(to - 0.1 - DOOR.width, Math.max(from + 0.1, middle - DOOR.width / 2))
  })
  const start = starts.find((it) =>
    hanging.every((at) => at[axis] < it - 0.25 || at[axis] > it + DOOR.width + 0.25),
  )
  if (start === undefined) return null
  return { from: start, to: start + DOOR.width, head: inside.from[1] + DOOR.height }
}

/** What stands higher than this above a roof has a mast under it. */
const NEEDS_MAST = 0.3

function mastsOf(model: Planned, turns: number, rooms: readonly RoomPlan[]): Plan['masts'] {
  return model.equipment
    .filter((it) => isInTheOpen(it, model))
    .flatMap(({ position }) => {
      const to = toPlan(position, turns)
      const [x, y, z] = to
      const under = rooms
        .filter(({ inside: { from, to: end } }) => {
          return x > from[0] && x < end[0] && z > from[2] && z < end[2] && end[1] < y
        })
        .map(({ inside, ceiling }) => inside.to[1] + ceiling.thickness)
      const foot = Math.max(GROUND, ...under)
      return y - foot > NEEDS_MAST ? [{ from: [x, foot, z] as const, to }] : []
    })
}

const compassOf = (view: ViewSide, turns: number): Compass =>
  COMPASS[(VIEW_SIDES.indexOf(view) + turns) % 4] ?? 'south'

const blockOf = (at: Position, size: Room['size'], turns: number): Block =>
  around([
    toPlan(at, turns),
    toPlan(
      { x_m: at.x_m + size.width_m, y_m: at.y_m + size.depth_m, z_m: at.z_m + size.height_m },
      turns,
    ),
  ])

/** The room that equipment takes on the floor, for what is to stand around it. */
export function footprintsOf(model: Planned, turns: number): Block[] {
  return model.equipment.flatMap((it) => {
    const type = describedIn(model, it.type)
    // There is a floor for other things under what hangs from the ceiling.
    if (it.room === undefined || !type || type.look.below_ceiling_m !== undefined) return []
    const { size } = asWideAs(type, it).look
    const { position: at, rotation_deg: turned } = it
    const isAcross = Math.round(turned / 90) % 2 !== 0
    const [width, depth] = isAcross ? [size.depth_m, size.width_m] : [size.width_m, size.depth_m]
    const corner = { x_m: at.x_m - width / 2, y_m: at.y_m - depth / 2, z_m: at.z_m }
    return [blockOf(corner, { width_m: width, depth_m: depth, height_m: size.height_m }, turns)]
  })
}

/** Whether no other room on the same floor stands between a side of the room and the viewer. */
function isInFront(room: Room, side: Compass, rooms: readonly Room[]): boolean {
  const isAlongX = side === 'east' || side === 'west'
  const reachOf = ({ position: at, size }: Room) => ({
    x: [at.x_m, at.x_m + size.width_m] as const,
    y: [at.y_m, at.y_m + size.depth_m] as const,
  })
  const own = reachOf(room)
  return rooms.every((it) => {
    if (it === room || Math.abs(it.position.z_m - room.position.z_m) >= SAME_FLOOR) return true
    const other = reachOf(it)
    const [a, b] = isAlongX ? [own.y, other.y] : [own.x, other.x]
    if (Math.min(a[1], b[1]) - Math.max(a[0], b[0]) < 0.1) return true
    const [c, d] = isAlongX ? [own.x, other.x] : [own.y, other.y]
    return side === 'east' || side === 'north' ? d[0] < c[1] : d[1] > c[0]
  })
}

/**
 * The side to cut open: the one from which the most rooms can be seen, and of those the one with the
 * least glass, opposite the most glass. The windows are then in the back of the picture, with the
 * light that comes through them.
 */
function openSide(rooms: readonly Room[]): Compass {
  const glass = COMPASS.map((side) =>
    rooms
      .flatMap(({ sides }) => (sides[side].faces === 'outdoor' ? (sides[side].windows ?? []) : []))
      .reduce((area, window) => area + window.width_m * window.height_m, 0),
  )
  const seen = COMPASS.map((side) => rooms.filter((it) => isInFront(it, side, rooms)).length)
  const most = Math.max(...seen)
  const worth = COMPASS.map((_, i) =>
    seen[i] === most ? (glass[(i + 2) % 4] ?? 0) - 10 * (glass[i] ?? 0) : -Infinity,
  )
  return COMPASS[worth.indexOf(Math.max(...worth))] ?? 'south'
}

function planRoom(
  room: Room,
  turns: number,
  before: ReadonlySet<string>,
  constructions: ReadonlyMap<string, Construction>,
  frames: ReadonlyMap<string, number>,
  floors: readonly FloorPlan[],
  coverOf: (side: Compass) => MaterialName | undefined,
): RoomPlan {
  const { position: at, size, sides } = room
  const inside = blockOf(at, size, turns)
  const layersOf = ({ construction }: Side) =>
    (constructions.get(construction)?.layers ?? []).filter(
      ({ material }) => !IS_GROUND.test(material),
    )
  const thicknessOf = (side: Side) =>
    layersOf(side).reduce((sum, layer) => sum + layer.thickness_m, 0) || DEFAULT_THICKNESS

  const isAir = (side: Side) => {
    const layers = layersOf(side)
    return layers.length > 0 && layers.every(({ material }) => IS_AIR.test(material))
  }

  const isAboveGround = at.z_m > GROUND - SAME_FLOOR / 2
  const wall = (view: ViewSide): WallPlan | null => {
    const compass = compassOf(view, turns)
    const side = sides[compass]
    const next = nextRoom(side.faces)
    if (next !== undefined && before.has(next)) return null
    const layers = layersOf(side)
    // The file can say of an outer wall that it is as warm behind it, to leave it out of the sums.
    const cover = isAboveGround ? coverOf(compass) : undefined
    const isOpen = isAir(side)
    return {
      ...(isOpen && { isOpen }),
      thickness: thicknessOf(side),
      isOuter: side.faces === 'outdoor',
      isFacade: side.faces === 'outdoor' || cover !== undefined,
      isBetweenRooms: next !== undefined,
      inside: lookOf(layers.at(0)?.material, 'wall'),
      outside:
        cover ?? lookOf(layers.at(-1)?.material, side.faces === 'outdoor' ? 'concrete' : 'wall'),
      openings: isOpen ? [] : openings(room, compass, view, turns, frames),
      door: null,
    }
  }
  const slab = (name: keyof Sides, other: MaterialName): SlabPlan => ({
    thickness: thicknessOf(sides[name]),
    surface: lookOf(layersOf(sides[name])[0]?.material, other),
  })

  const isTiled = IS_TILED.test(constructions.get(sides.floor.construction)?.name ?? '')
  const floor: SlabPlan = { ...slab('floor', 'screed'), ...(isTiled && { surface: 'tile' }) }
  // A cold room is lined with steel, and its floor looks like its walls whatever is under that.
  const isLined = lookOf(layersOf(sides.north)[0]?.material, 'wall') === 'coldPanel'
  return {
    id: room.id,
    name: room.name,
    inside,
    walls: { front: wall('front'), right: wall('right'), back: wall('back'), left: wall('left') },
    // Wood is boards on a wall and parquet on a floor.
    floor: isLined
      ? { ...floor, surface: 'coldPanel' }
      : floor.surface === 'plank'
        ? { ...floor, surface: 'oak' }
        : floor,
    ceiling: slab('ceiling', 'wall'),
    below: null,
    use: room.use ?? 'office',
    level: levelAt(floors, at.z_m),
    isBehind: false,
    openSides: VIEW_SIDES.filter((view) => isAir(sides[compassOf(view, turns)])),
    doors: {},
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
export function outlineOf({
  inside: { from, to },
  walls,
  floor,
  ceiling,
}: SpacePlan): [Point, Point] {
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

/** Whether equipment stands in the open, as a weather station does: no duct or pipe can join it. */
function isInTheOpen({ room, type }: Equipment, model: Planned): boolean {
  const joints = describedIn(model, type)?.connections ?? []
  return room === undefined && !joints.some(({ medium }) => medium === 'air' || medium === 'water')
}

/**
 * Whether it takes its air from the outdoors and blows it out there, as a dry cooler does. A house
 * around it would be in the way of that.
 */
function coolsOutdoors({ id, room }: Equipment, { connections }: Planned): boolean {
  const others = connections
    .filter(({ medium, from, to }) => medium === 'air' && (from.id === id || to.id === id))
    .map(({ from, to }) => (from.id === id ? to.id : from.id))
  return room === undefined && others.length > 0 && others.every((it) => it === 'outdoor')
}

/**
 * The building file has no room for this equipment, only where it stands. So the space is as large
 * as the equipment needs, and stands on the roof or beside the building, wherever that is.
 */
function plantSpace(model: Planned, turns: number, outline: Block): Block | null {
  const places = model.equipment
    .filter((it) => it.room === undefined && !isInTheOpen(it, model) && !coolsOutdoors(it, model))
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

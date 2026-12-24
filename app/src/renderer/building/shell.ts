import type { Group } from 'three/webgpu'
import { box, cylinder, Parts } from '../scene/geometry'
import type { MaterialName, Materials } from '../scene/materials'
import {
  type Block,
  type Door,
  GROUND,
  isOnGround,
  type Opening,
  type Plan,
  PLANT_WALL,
  type SpacePlan,
  VIEW_SIDES,
  type ViewSide,
  type WallPlan,
} from './plan'
import { addCanopy, addCurtain, addRoofEdge, curtainsOf } from './facade'
import { addCover, addSlopingRoof } from './roof'
import { fill, snowBlanket } from './surfaces'

/** What stands still between one floor and the next one. */
export interface Storey {
  /** The height of its floor. */
  base: number
  /** Here it is cut open: right above its walls, and below everything over them. */
  cut: number
  /** The highest cut of all storeys on the same floor, whose rooms can differ a little in height. */
  floorCut: number
  /** The walls on the open side. */
  front: Group
  /** The floor, the other walls and the stairs. */
  shell: Group
  /** The ceilings, and the roof where nothing is above them. */
  lid: Group
  /** The snow that lies on that roof. */
  roofSnow: Group
}

export interface Shell {
  /** From the lowest one to the highest one. */
  storeys: Storey[]
  /** The glass in front of the plant space. */
  plantFront: Group
  /** The other walls and the roof of the plant space, and the masts on the roof. */
  plant: Group
  plantSnow: Group
  /** The lamps in the plant space, which are always on. */
  plantLamps: Group
}

/** How thick what covers a floor or a ceiling is drawn. */
const COVER = 0.02
/** How thick the dark top of a wall is, where it is cut. */
const CAP = 0.01
/** The metal on top of the wall around a roof. */
const COPING = 0.04
/** What covers a wall also covers the floors behind it, so little outside them that it is not seen. */
const SKIN = 0.006

/** Builds everything of the building that stands still, with the sizes in the plan. */
export function createShell(plan: Plan, materials: Materials): Shell {
  const spaces: SpacePlan[] = [...plan.rooms, ...plan.hollows]
  const bases = [...new Set(spaces.map(({ inside }) => inside.from[1]))].sort((a, b) => a - b)
  const { exterior } = plan
  const storeys = bases.map((base, i): Omit<Storey, 'floorCut'> & { level: number | null } => {
    const parts = { front: new Parts(), shell: new Parts(), lid: new Parts() }
    const roofSnow = new Parts()
    const here = spaces.filter(({ inside }) => inside.from[1] === base)
    const top = Math.max(...here.map(({ inside }) => inside.to[1]))
    const isAbove = isAboveGround(base)
    const isGlazed = exterior.isFrontGlazed && isAbove
    for (const space of here) {
      addFloor(parts.shell, space)
      addLid(parts.lid, space)
      for (const side of VIEW_SIDES) {
        const wall = space.walls[side]
        if (!wall) continue
        const isFront = isOpened(side, wall)
        if (isFront && isAbove) addCorners(parts.front, space, exterior.isFrontGlazed)
        // Glass closes what is above the ground, and what is in the ground stays open below it.
        if (isFront && exterior.isFrontGlazed) continue
        addWall(isFront ? parts.front : parts.shell, space, side, wall)
        addSkins(isFront ? [parts.front, parts.front] : [parts.shell, parts.lid], space, side, wall)
      }
      addCuts(parts.shell, space)
    }
    const { entrance } = exterior
    if (entrance && isOnGround(base)) {
      addCanopy(entrance.side === 'front' ? parts.front : parts.shell, entrance, base)
    }
    const open = here.filter(({ below }) => below === null)
    const { shape, cover, parapet } = exterior.roof
    const isFlat = shape === 'flat' || !isAbove
    const edge = isFlat ? parapet : 0
    if (isGlazed) {
      const low = Math.min(...here.map(({ inside, floor }) => inside.from[1] - floor.thickness))
      for (const curtain of curtainsOf(here, (it) => isOpened('front', it.walls.front))) {
        addCurtain(parts.front, curtain, { low, base, top, storey: i })
      }
      const roofTop = Math.max(...open.map(topOf))
      for (const curtain of curtainsOf(open, (it) => isOpened('front', it.walls.front))) {
        addRoofEdge(parts.front, curtain, [top - 0.02, roofTop + (edge > 0 ? edge + COPING : 0)])
      }
    }
    if (edge > 0) {
      for (const space of open) addParapet(parts, roofSnow, space, edge, isGlazed)
    }
    for (const roof of roofsOf(open)) {
      if (shape !== 'flat' && isAbove) {
        const wall = open[0]?.walls.back?.outside ?? 'concrete'
        addSlopingRoof(parts.lid, roofSnow, roof, shape, { wall, cover, turns: plan.turns })
        continue
      }
      const pieces = aroundPlant(roof, plan)
      if (isAbove) addCover(parts.lid, cover, pieces)
      for (const piece of pieces) {
        roofSnow.add('snow', snowBlanket(piece, roof.from[1], ROOF_SNOW))
      }
    }
    for (const core of plan.stairs) addStairs(parts.shell, core, base, top)
    return {
      base,
      level: plan.rooms.find(({ inside }) => inside.from[1] === base)?.level ?? null,
      cut: top + CAP * 1.5,
      front: parts.front.build(materials),
      shell: parts.shell.build(materials),
      lid: parts.lid.build(materials),
      roofSnow: roofSnow.build(materials),
    }
  })

  const plant = {
    front: new Parts(),
    shell: new Parts(),
    roofSnow: new Parts(),
    lamps: new Parts(),
  }
  if (plan.plant) addPlantSpace(plant, plan.plant)
  for (const { from, to } of plan.masts) {
    const height = to[1] - from[1]
    plant.shell.add('galvanised', cylinder(0.035, height, 16), [
      from[0],
      from[1] + height / 2,
      from[2],
    ])
    plant.shell.add('frame', cylinder(0.2, 0.03, 24), [from[0], from[1] + 0.015, from[2]])
  }
  return {
    storeys: storeys.map(({ level, ...storey }) => {
      const onFloor = storeys.filter((it) => level !== null && it.level === level)
      return { ...storey, floorCut: Math.max(storey.cut, ...onFloor.map(({ cut }) => cut)) }
    }),
    plantFront: plant.front.build(materials),
    plant: plant.shell.build(materials),
    plantSnow: plant.roofSnow.build(materials),
    plantLamps: plant.lamps.build(materials),
  }
}

/** The walls that are taken away to look into the building. */
const isOpened = (side: ViewSide, wall: WallPlan | null) =>
  side === 'front' && !wall?.isBetweenRooms

const reach = (space: SpacePlan, side: ViewSide) => space.walls[side]?.thickness ?? 0

/** The outside of the walls of a space, on the ground. */
function footOf(space: SpacePlan): { x0: number; x1: number; z0: number; z1: number } {
  const { from, to } = space.inside
  return {
    x0: from[0] - reach(space, 'left'),
    x1: to[0] + reach(space, 'right'),
    z0: from[2] - reach(space, 'back'),
    z1: to[2] + reach(space, 'front'),
  }
}

function addFloor(parts: Parts, space: SpacePlan): void {
  const { inside, floor } = space
  const { x0, x1, z0, z1 } = footOf(space)
  const low = inside.from[1]
  fill(parts, floor.surface, {
    from: [inside.from[0], low - COVER, inside.from[2]],
    to: [inside.to[0], low, inside.to[2]],
  })
  fill(parts, 'concrete', {
    from: [x0, low - floor.thickness, z0],
    to: [x1, low - COVER, z1 - COVER],
  })
  fill(parts, 'cut', {
    from: [x0, low - floor.thickness, z1 - COVER],
    to: [x1, low - COVER, z1],
  })
}

/** How high what is over a room reaches. */
const topOf = ({ inside, ceiling, below }: SpacePlan): number =>
  Math.min(inside.to[1] + ceiling.thickness, (below ?? Infinity) - COVER)

function addLid(parts: Parts, space: SpacePlan): void {
  const { inside, ceiling } = space
  if (ceiling.thickness === 0) return
  const { x0, x1, z0, z1 } = footOf(space)
  const [high, top] = [inside.to[1], topOf(space)]
  fill(parts, ceiling.surface, {
    from: [inside.from[0], high, inside.from[2]],
    to: [inside.to[0], high + COVER, inside.to[2]],
  })
  fill(parts, 'concrete', { from: [x0, high + COVER, z0], to: [x1, top, z1 - COVER] })
  fill(parts, 'cut', { from: [x0, high + CAP, z1 - COVER], to: [x1, top, z1] })
  // Closes what is left between the top of each wall and the slab.
  for (const block of wallTops(space)) {
    fill(parts, 'concrete', {
      from: [block.from[0], high + CAP, block.from[2]],
      to: [block.to[0], high + COVER, block.to[2]],
    })
  }
}

/** The ground that the walls of a space stand on, except one that is opened. */
function wallTops(space: SpacePlan): Block[] {
  const { from, to } = space.inside
  const { x0, x1, z0, z1 } = footOf(space)
  const high = to[1]
  const front: Block = { from: [from[0], high, to[2]], to: [to[0], high + CAP, z1] }
  return [
    ...(isOpened('front', space.walls.front) ? [] : [front]),
    { from: [x0, high, z0], to: [x1, high + CAP, from[2]] },
    { from: [x0, high, from[2]], to: [from[0], high + CAP, z1] },
    { from: [to[0], high, from[2]], to: [x1, high + CAP, z1] },
  ]
}

/** Where it is cut, the inside of floors and walls is dark, as in a drawing. */
function addCuts(parts: Parts, space: SpacePlan): void {
  const { inside } = space
  const { x0, x1 } = footOf(space)
  for (const [from, to] of [
    [x0, inside.from[0]],
    [inside.to[0], x1],
  ] as const) {
    fill(parts, 'cut', {
      from: [from, inside.from[1], inside.to[2]],
      to: [to, inside.to[1], inside.to[2] + CAP],
    })
  }
  for (const block of wallTops(space)) fill(parts, 'cut', block)
}

/** Covers the edges of the floor and of the ceiling with what the wall between them is made of. */
function addSkins(
  [floorParts, lidParts]: readonly [Parts, Parts],
  space: SpacePlan,
  side: ViewSide,
  wall: WallPlan,
): void {
  const { inside, floor } = space
  if (!wall.isFacade || !isAboveGround(inside.from[1])) return
  const place = placeOn(space, side)
  const isAcross = side === 'front' || side === 'back'
  const { x0, x1, z0, z1 } = footOf(space)
  const along: [number, number] = isAcross ? [x0 - SKIN, x1 + SKIN] : [z0 - SKIN, z1]
  const depth: [number, number] = [wall.thickness, wall.thickness + SKIN]
  const base = inside.from[1]
  // Below the ground floor is the ground.
  const low = isOnGround(base) ? base - 0.15 : base - floor.thickness
  fill(floorParts, wall.outside, place(along, [low, base], depth))
  fill(lidParts, wall.outside, place(along, [inside.to[1], topOf(space)], depth))
  if (isAcross) return
  // The wall at the back ends here, and its plaster would be seen.
  fill(floorParts, wall.outside, place([z0, inside.from[2]], [base, inside.to[1]], depth))
}

/** Closes the ends of a front beside the walls that meet it there. */
function addCorners(parts: Parts, space: SpacePlan, isGlazed: boolean): void {
  const { from, to } = space.inside
  const { x0, x1, z1 } = footOf(space)
  const [low, high] = [from[1], to[1]]
  for (const [side, inner, outer] of [
    ['left', from[0], x0 - SKIN],
    ['right', to[0], x1 + SKIN],
  ] as const) {
    const wall = space.walls[side]
    if (!wall?.isFacade) continue
    // A front of glass leaves the whole corner open, and the other one only shows its plaster.
    const reach = isGlazed ? inner : outer + Math.sign(inner - outer) * SKIN
    fill(parts, wall.outside, {
      from: [Math.min(reach, outer), low, to[2] + CAP],
      to: [Math.max(reach, outer), high, z1],
    })
  }
}

/** Whether a floor at this height is on the ground or higher up. */
const isAboveGround = (base: number) => base > GROUND - 0.5

/** The wall around a flat roof, with metal and snow on it. */
function addParapet(
  { front, lid }: Record<'front' | 'lid', Parts>,
  snow: Parts,
  space: SpacePlan,
  height: number,
  isGlazed: boolean,
): void {
  const { from, to } = space.inside
  const { x0, x1, z0, z1 } = footOf(space)
  const top = topOf(space)
  const high = top + height
  for (const [side, block] of [
    ['back', { from: [x0, top, z0], to: [x1, high, from[2]] }],
    ['left', { from: [x0, top, from[2]], to: [from[0], high, z1] }],
    ['right', { from: [to[0], top, from[2]], to: [x1, high, z1] }],
    ['front', { from: [x0, top, to[2]], to: [x1, high, z1] }],
  ] as const) {
    const wall = space.walls[side]
    // A front of glass has an edge of its own.
    if (!wall?.isFacade || (side === 'front' && isGlazed)) continue
    const parts = side === 'front' ? front : lid
    fill(parts, wall.outside, block)
    const { from: low, to: end } = block
    fill(parts, 'roofing', {
      from: [low[0] - 0.03, high, low[2] - 0.03],
      to: [end[0] + 0.03, high + COPING, end[2] + (side === 'back' ? 0.03 : 0)],
    })
    // The front is taken away, and its snow with it. On the metal there is some anyway.
    if (side === 'front') continue
    fill(snow, 'snow', {
      from: [low[0] - 0.02, high + COPING, low[2] - 0.02],
      to: [end[0] + 0.02, high + COPING + 0.05, end[2] + (side === 'back' ? 0.02 : 0)],
    })
  }
}

const [CORE_WALL, STEPS] = [0.12, 16]
/** The doors of a core, and the least room beside each of them. */
const CORE_DOOR = { width: 0.95, height: 2.1, gap: 0.15 }

/** The part of a core with stairs and a lift between a floor and its ceiling. */
function addStairs(parts: Parts, core: Block, base: number, top: number): void {
  const [low, high] = [Math.max(core.from[1], base), Math.min(core.to[1], top)]
  if (high - low < 1) return
  const [x0, x1, z0, z1] = [core.from[0], core.to[0], core.from[2], core.to[2]]
  const middle = (x0 + x1) / 2
  const wall = (from: [number, number], to: [number, number]) => {
    fill(parts, 'plank', { from: [from[0], low, from[1]], to: [to[0], high, to[1]] })
    fill(parts, 'cut', { from: [from[0], high, from[1]], to: [to[0], high + CAP, to[1]] })
  }
  wall([x0, z0], [x1, z0 + CORE_WALL])
  wall([x0, z1 - CORE_WALL], [x1, z1])
  for (const x of [x0, middle - CORE_WALL / 2, x1 - CORE_WALL]) {
    wall([x, z0 + CORE_WALL], [x + CORE_WALL, z1 - CORE_WALL])
  }
  // The stairs are on the left, and the lift on the right.
  const [from, to] = [x0 + CORE_WALL, middle - CORE_WALL / 2]
  for (let i = 0; i < STEPS; i++) {
    const at = from + ((to - from) * i) / STEPS
    fill(parts, 'concrete', {
      from: [at, low + ((high - low) * i) / STEPS, z0 + CORE_WALL],
      to: [at + (to - from) / STEPS, low + ((high - low) * (i + 1)) / STEPS, z1 - CORE_WALL],
    })
  }
  const height = Math.min(CORE_DOOR.height, high - low - 0.1)
  const addCoreDoor = (material: MaterialName, x: number) => {
    parts.add(material, box(CORE_DOOR.width, height, 0.03), [x, low + height / 2, z1 + 0.01])
  }
  // A narrow core has only the door to the stairs, and a very narrow one has none in front.
  const width = x1 - x0
  if (width >= 2 * CORE_DOOR.width + 3 * CORE_DOOR.gap) {
    const lift = x1 - CORE_DOOR.gap - CORE_DOOR.width / 2
    addCoreDoor('dark', lift - CORE_DOOR.width - CORE_DOOR.gap)
    addCoreDoor('steel', lift)
    parts.add('black', box(0.1, 0.18, 0.02), [x1 - CORE_DOOR.gap / 2, low + 1.2, z1 + 0.01])
  } else if (width >= CORE_DOOR.width + 2 * CORE_DOOR.gap) {
    addCoreDoor('dark', middle)
  }
}

/** Puts a part of a wall in its place. `depth` is measured from the room outwards. */
type Place = (along: [number, number], height: [number, number], depth: [number, number]) => Block

function placeOn({ inside }: SpacePlan, side: ViewSide): Place {
  return ([a0, a1], [y0, y1], [d0, d1]) => {
    switch (side) {
      case 'front':
        return { from: [a0, y0, inside.to[2] + d0], to: [a1, y1, inside.to[2] + d1] }
      case 'back':
        return { from: [a0, y0, inside.from[2] - d1], to: [a1, y1, inside.from[2] - d0] }
      case 'right':
        return { from: [inside.to[0] + d0, y0, a0], to: [inside.to[0] + d1, y1, a1] }
      case 'left':
        return { from: [inside.from[0] - d1, y0, a0], to: [inside.from[0] - d0, y1, a1] }
    }
  }
}

function addWall(parts: Parts, room: SpacePlan, side: ViewSide, wall: WallPlan): void {
  const { inside } = room
  const isAcross = side === 'front' || side === 'back'
  // The front and the back go on to the corners, and the ends stand between them.
  const [from, to] = isAcross
    ? [inside.from[0] - reach(room, 'left'), inside.to[0] + reach(room, 'right')]
    : [inside.from[2], inside.to[2]]
  const place = placeOn(room, side)
  const middle = wall.thickness / 2
  const { door } = wall
  // A door in a glass wall is a part of the glass.
  const isInGlass =
    door !== null && wall.openings.some(({ from: a, to: b }) => a <= door.from && b >= door.to)
  const doorway =
    door && !isInGlass
      ? [{ from: door.from, to: door.to, sill: inside.from[1], head: door.head }]
      : []
  for (const { along, height } of around(
    [...wall.openings, ...doorway],
    [from, to],
    [inside.from[1], inside.to[1]],
  )) {
    // The inside goes on to where the windows are, so that the sides of the holes are plaster.
    fill(parts, wall.inside, place(along, height, [0, middle]))
    fill(parts, wall.outside, place(along, height, [middle, wall.thickness]))
  }
  for (const opening of wall.openings) {
    if (opening.isEntrance) addDoors(parts, opening, place, wall.thickness)
    else if (wall.isOuter) addWindow(parts, opening, place, middle)
    else addPartition(parts, opening, place, middle)
  }
  if (door) addDoor(parts, door, inside.from[1], place, wall.thickness, isInGlass)
}

/** From one post of a glass wall to the next, and the height of the bar across it. */
const [POSTS, BAR] = [1.5, 2.15]

/** A wall of glass between two rooms, with thin dark posts. */
function addPartition(parts: Parts, opening: Opening, place: Place, middle: number): void {
  const { from, to, sill, head } = opening
  const depth: [number, number] = [middle - 0.025, middle + 0.025]
  const panes = Math.max(1, Math.round((to - from) / POSTS))
  for (let i = 0; i <= panes; i++) {
    const at = from + (i * (to - from - 0.05)) / panes
    fill(parts, 'frame', place([at, at + 0.05], [sill, head], depth))
  }
  for (const height of [sill, sill + BAR, head - 0.06]) {
    if (height + 0.06 > head) continue
    fill(parts, 'frame', place([from, to], [height, height + 0.06], depth))
  }
  fill(parts, 'glass', place([from, to], [sill, head], [middle - 0.01, middle + 0.01]))
}

/** A door that is shut, with its frame and a handle on both sides. */
function addDoor(
  parts: Parts,
  { from, to, head }: Door,
  floor: number,
  place: Place,
  thickness: number,
  isGlass: boolean,
): void {
  const middle = thickness / 2
  const around: [number, number] = isGlass
    ? [middle - 0.045, middle + 0.045]
    : [-0.015, thickness + 0.015]
  for (const [along, height] of [
    [
      [from, from + 0.06],
      [floor, head],
    ],
    [
      [to - 0.06, to],
      [floor, head],
    ],
    [
      [from, to],
      [head - 0.06, head],
    ],
  ] as [[number, number], [number, number]][]) {
    fill(parts, 'frame', place(along, height, around))
  }
  if (!isGlass) {
    const leaf = [middle - 0.025, middle + 0.025] as [number, number]
    fill(parts, 'plank', place([from + 0.06, to - 0.06], [floor + 0.01, head - 0.06], leaf))
  }
  const handle: [number, number] = [middle - 0.075, middle + 0.075]
  fill(parts, 'steel', place([to - 0.22, to - 0.1], [floor + 1.02, floor + 1.045], handle))
}

interface Piece {
  along: [number, number]
  height: [number, number]
}

/** Cuts a wall into the pieces around its windows. */
function around(
  windows: readonly Omit<Opening, 'frameShare'>[],
  [from, to]: [number, number],
  [bottom, top]: [number, number],
): Piece[] {
  const edges = [from, to, ...windows.flatMap((it) => [it.from, it.to])].sort((a, b) => a - b)
  return edges.slice(1).flatMap((end, i) => {
    const start = edges[i] ?? end
    if (end - start < 1e-6) return []
    const holes = windows
      .filter((it) => it.from <= start + 1e-6 && it.to >= end - 1e-6)
      .sort((a, b) => a.sill - b.sill)
    const pieces: Piece[] = []
    let low = bottom
    for (const { sill, head } of holes) {
      if (sill > low) pieces.push({ along: [start, end], height: [low, sill] })
      low = head
    }
    if (top > low) pieces.push({ along: [start, end], height: [low, top] })
    return pieces
  })
}

/** From one post of the doors into the building to the next, and the height of the bar above them. */
const [LEAF, DOOR_BAR] = [1.53, 2.3]

/** Doors of glass from the floor up, as in the 3D design. */
function addDoors(
  parts: Parts,
  { from, to, sill, head }: Opening,
  place: Place,
  thickness: number,
): void {
  const depth: [number, number] = [thickness * 0.55 - 0.045, thickness * 0.55 + 0.045]
  const middle = (depth[0] + depth[1]) / 2
  const leaves = Math.max(2, Math.round((to - from) / LEAF))
  for (let i = 0; i <= leaves; i++) {
    const at = from + (i * (to - from - 0.06)) / leaves
    fill(parts, 'frame', place([at, at + 0.06], [sill, head], depth))
  }
  for (const [low, high] of [
    [sill, sill + 0.08],
    [sill + DOOR_BAR, sill + DOOR_BAR + 0.06],
    [head - 0.06, head],
  ] as const) {
    if (high <= head) fill(parts, 'frame', place([from, to], [low, high], depth))
  }
  fill(parts, 'glass', place([from, to], [sill, head], [middle - 0.01, middle + 0.01]))
  // The two leaves in the middle have handles.
  const pair = from + (Math.floor(leaves / 2) * (to - from - 0.06)) / leaves
  for (const along of [pair - 0.12, pair + 0.15]) {
    const outside: [number, number] = [depth[1] + 0.03, depth[1] + 0.06]
    fill(parts, 'steel', place([along, along + 0.03], [sill + 0.7, sill + 1.5], outside))
  }
}

const FRAME_DEPTH = 0.08

function addWindow(parts: Parts, opening: Opening, place: Place, middle: number): void {
  const { from, to, sill, head } = opening
  const [width, height] = [to - from, head - sill]
  const panes = Math.max(1, Math.round(width / 1.1))
  const bar = barWidth(width, height, panes, opening.frameShare)
  const depth: [number, number] = [middle - FRAME_DEPTH / 2, middle + FRAME_DEPTH / 2]
  fill(parts, 'frame', place([from, to], [sill, sill + bar], depth))
  fill(parts, 'frame', place([from, to], [head - bar, head], depth))
  for (let i = 0; i <= panes; i++) {
    const start = from + (i * (width - bar)) / panes
    fill(parts, 'frame', place([start, start + bar], [sill + bar, head - bar], depth))
  }
  fill(parts, 'glass', place([from, to], [sill, head], [middle - 0.01, middle + 0.01]))
  // The board on the inside
  fill(
    parts,
    'white',
    place([from - 0.05, to + 0.05], [sill - 0.03, sill + 0.004], [-0.1, depth[0]]),
  )
}

/** How wide the bars of a frame are when they take `share` of the window. */
export function barWidth(width: number, height: number, panes: number, share: number): number {
  // What is left between the bars, (width - uprights * bar) * (height - 2 * bar), is the glass.
  const uprights = panes + 1
  const [a, b, c] = [2 * uprights, 2 * width + uprights * height, share * width * height]
  return (b - Math.sqrt(b * b - 4 * a * c)) / (2 * a)
}

/** A light house of wood and glass, as the fan room in the 3D design. */
function addPlantSpace(
  { front, shell, roofSnow, lamps }: Record<'front' | 'shell' | 'roofSnow' | 'lamps', Parts>,
  { from, to }: Block,
): void {
  const [x0, x1, z0, z1] = [from[0], to[0], from[2], to[2]]
  const [floor, top] = [from[1], to[1]]
  const wall = PLANT_WALL
  fill(shell, 'screed', { from: [x0, floor - 0.05, z0], to: [x1, floor, z1] })
  const height: [number, number] = [floor - 0.05, top]
  fill(shell, 'plank', {
    from: [x0 - wall, height[0], z0 - wall],
    to: [x1 + wall, height[1], z0],
  })
  for (const [start, end] of [
    [x0 - wall, x0],
    [x1, x1 + wall],
  ] as const) {
    fill(shell, 'plank', { from: [start, height[0], z0], to: [end, height[1], z1] })
  }
  fill(shell, 'frame', {
    from: [x0 - wall - 0.05, top, z0 - wall - 0.05],
    to: [x1 + wall + 0.05, top + 0.18, z1 + 0.1],
  })
  roofSnow.add(
    'snow',
    snowBlanket(
      { from: [x0 - wall, 0, z0 - wall], to: [x1 + wall, 0, z1 + 0.05] },
      top + 0.18,
      0.13,
    ),
  )

  const bays = Math.max(1, Math.round((x1 - x0) / 3))
  for (let i = 0; i <= bays; i++) {
    const x = x0 + 0.04 + (i * (x1 - x0 - 0.08)) / bays
    fill(shell, 'frame', { from: [x - 0.04, floor, z1 - 0.08], to: [x + 0.04, top, z1] })
  }
  fill(front, 'glass', { from: [x0, floor, z1 + 0.01], to: [x1, top, z1 + 0.03] })

  const length = (x1 - x0) * 0.7
  const [x, z] = [(x0 + x1) / 2, (z0 + z1) / 2]
  for (const away of [-0.9, 0.9]) {
    lamps.add('lamp', box(length, 0.03, 0.08), [x, top - 0.12, z + away])
    shell.add('black', box(length + 0.04, 0.04, 0.1), [x, top - 0.085, z + away])
    for (const side of [-0.4, 0.4]) {
      shell.add('black', cylinder(0.006, 0.08, 6), [x + side * length, top - 0.04, z + away])
    }
  }
}

/** The top of the roofs. Rooms that lie side by side under one roof have one together. */
function roofsOf(spaces: readonly SpacePlan[]): Block[] {
  const blocks = spaces.map((space): Block => {
    const { x0, x1, z0, z1 } = footOf(space)
    const top = topOf(space)
    return { from: [x0, top, z0], to: [x1, top, z1] }
  })
  const areaOf = ({ from, to }: Block) => (to[0] - from[0]) * (to[2] - from[2])
  const isLevel = blocks.every(({ from }) => Math.abs(from[1] - (blocks[0]?.from[1] ?? 0)) < 0.05)
  const [first] = blocks
  if (!first || !isLevel) return blocks
  const all = blocks.reduce(
    (sum, { from, to }): Block => ({
      from: [Math.min(sum.from[0], from[0]), from[1], Math.min(sum.from[2], from[2])],
      to: [Math.max(sum.to[0], to[0]), to[1], Math.max(sum.to[2], to[2])],
    }),
    first,
  )
  // The gaps between the rooms are thin walls, or something else is there.
  const covered = blocks.reduce((sum, block) => sum + areaOf(block), 0)
  return covered > 0.97 * areaOf(all) ? [all] : blocks
}

/** How deep the snow on a roof is drawn. */
const ROOF_SNOW = 0.14

/** The pieces of a roof around the plant space, if that stands there. */
function aroundPlant({ from, to }: Block, { plant }: Plan): Block[] {
  const top = from[1]
  const [x0, x1, z0, z1] = [from[0] + 0.06, to[0] - 0.06, from[2] + 0.06, to[2] - 0.03]
  const isOnRoof =
    plant !== null &&
    plant.from[1] > top - 0.3 &&
    plant.from[0] < x1 &&
    plant.to[0] > x0 &&
    plant.from[2] < z1 &&
    plant.to[2] > z0
  const hole = isOnRoof
    ? {
        x0: Math.max(x0, plant.from[0] - PLANT_WALL),
        x1: Math.min(x1, plant.to[0] + PLANT_WALL),
        z0: Math.max(z0, plant.from[2] - PLANT_WALL),
        z1: Math.min(z1, plant.to[2] + 0.02),
      }
    : { x0: x1, x1, z0, z1 }
  const pieces = [
    [x0, hole.x0, z0, z1],
    [hole.x1, x1, z0, z1],
    [hole.x0, hole.x1, z0, hole.z0],
    [hole.x0, hole.x1, hole.z1, z1],
  ] as const
  return pieces
    .filter(([a, b, c, d]) => b - a >= 0.02 && d - c >= 0.02)
    .map(([a, b, c, d]) => ({ from: [a, top, c], to: [b, top, d] }))
}

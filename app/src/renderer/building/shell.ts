import type { Group } from 'three/webgpu'
import { box, cylinder, Parts } from '../scene/geometry'
import type { MaterialName, Materials } from '../scene/materials'
import {
  type Block,
  type Opening,
  type Plan,
  PLANT_WALL,
  type RoomPlan,
  VIEW_SIDES,
  type ViewSide,
  type WallPlan,
} from './plan'
import { snowBlanket } from './surroundings'

export interface Shell {
  /** The walls on the open side. */
  front: Group
  /** The other walls, the floors and the roof. */
  shell: Group
  /** The snow that lies on the roof. */
  roofSnow: Group
  /** The walls and the roof of the plant space. */
  plant: Group
  /** The lamps in the plant space, which are always on. */
  plantLamps: Group
}

/** How thick what covers a floor or a ceiling is drawn. */
const COVER = 0.02

/** Builds everything of the building that stands still, with the sizes in the plan. */
export function createShell(plan: Plan, materials: Materials): Shell {
  const front = new Parts()
  const shell = new Parts()
  const roofSnow = new Parts()
  const plant = new Parts()
  const plantLamps = new Parts()
  for (const room of plan.rooms) {
    addSlabs(shell, room)
    for (const side of VIEW_SIDES) {
      const wall = room.walls[side]
      if (wall) addWall(side === 'front' ? front : shell, room, side, wall)
    }
    addCuts(shell, room)
  }
  if (plan.plant) addPlantSpace({ front, shell: plant, roofSnow, plantLamps }, plan.plant)
  for (const room of plan.rooms) addRoofSnow(roofSnow, room, plan)
  return {
    front: front.build(materials),
    shell: shell.build(materials),
    roofSnow: roofSnow.build(materials),
    plant: plant.build(materials),
    plantLamps: plantLamps.build(materials),
  }
}

/** Adds a block along the axes. One without a size is left out. */
function fill(parts: Parts, material: MaterialName, { from, to }: Block): void {
  const size = [to[0] - from[0], to[1] - from[1], to[2] - from[2]] as const
  if (Math.min(...size) < 1e-4) return
  parts.add(material, box(...size), [
    (from[0] + to[0]) / 2,
    (from[1] + to[1]) / 2,
    (from[2] + to[2]) / 2,
  ])
}

const reach = (room: RoomPlan, side: ViewSide) => room.walls[side]?.thickness ?? 0

function addSlabs(parts: Parts, room: RoomPlan): void {
  const { inside, floor, ceiling } = room
  const [x0, x1] = [inside.from[0] - reach(room, 'left'), inside.to[0] + reach(room, 'right')]
  const [z0, z1] = [inside.from[2] - reach(room, 'back'), inside.to[2] + reach(room, 'front')]
  const [low, high] = [inside.from[1], inside.to[1]]
  fill(parts, floor.surface, {
    from: [inside.from[0], low - COVER, inside.from[2]],
    to: [inside.to[0], low, inside.to[2]],
  })
  fill(parts, 'concrete', {
    from: [x0, low - floor.thickness, z0],
    to: [x1, low - COVER, z1 - COVER],
  })
  fill(parts, ceiling.surface, {
    from: [inside.from[0], high, inside.from[2]],
    to: [inside.to[0], high + COVER, inside.to[2]],
  })
  fill(parts, 'concrete', {
    from: [x0, high + COVER, z0],
    to: [x1, high + ceiling.thickness, z1 - COVER],
  })
}

/** Where the front is cut, the inside of floors, ceilings and walls is dark, as in a drawing. */
function addCuts(parts: Parts, room: RoomPlan): void {
  const { inside, floor, ceiling } = room
  const [x0, x1] = [inside.from[0] - reach(room, 'left'), inside.to[0] + reach(room, 'right')]
  const outer = inside.to[2] + reach(room, 'front')
  const [low, high] = [inside.from[1], inside.to[1]]
  const slab = (from: number, to: number) => {
    fill(parts, 'cut', { from: [x0, from, outer - COVER], to: [x1, to, outer] })
  }
  slab(low - floor.thickness, low - COVER)
  slab(high + COVER, high + ceiling.thickness)
  for (const [from, to] of [
    [x0, inside.from[0]],
    [inside.to[0], x1],
  ] as const) {
    fill(parts, 'cut', { from: [from, low, inside.to[2]], to: [to, high, inside.to[2] + 0.01] })
  }
}

/** Puts a part of a wall in its place. `depth` is measured from the room outwards. */
type Place = (along: [number, number], height: [number, number], depth: [number, number]) => Block

function placeOn({ inside }: RoomPlan, side: ViewSide): Place {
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

function addWall(parts: Parts, room: RoomPlan, side: ViewSide, wall: WallPlan): void {
  const { inside } = room
  const isAcross = side === 'front' || side === 'back'
  // The front and the back go on to the corners, and the ends stand between them.
  const [from, to] = isAcross
    ? [inside.from[0] - reach(room, 'left'), inside.to[0] + reach(room, 'right')]
    : [inside.from[2], inside.to[2]]
  const place = placeOn(room, side)
  const middle = wall.thickness / 2
  for (const { along, height } of around(
    wall.openings,
    [from, to],
    [inside.from[1], inside.to[1]],
  )) {
    // The inside goes on to where the windows are, so that the sides of the holes are plaster.
    fill(parts, wall.inside, place(along, height, [0, middle]))
    fill(parts, wall.outside, place(along, height, [middle, wall.thickness]))
  }
  for (const opening of wall.openings) addWindow(parts, opening, place, middle)
}

interface Piece {
  along: [number, number]
  height: [number, number]
}

/** Cuts a wall into the pieces around its windows. */
function around(
  windows: readonly Opening[],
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
  { front, shell, roofSnow, plantLamps }: Record<Exclude<keyof Shell, 'plant'>, Parts>,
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
    plantLamps.add('lamp', box(length, 0.03, 0.08), [x, top - 0.12, z + away])
    shell.add('black', box(length + 0.04, 0.04, 0.1), [x, top - 0.085, z + away])
    for (const side of [-0.4, 0.4]) {
      shell.add('black', cylinder(0.006, 0.08, 6), [x + side * length, top - 0.04, z + away])
    }
  }
}

/** Snow on the roof of a room, with a hole where the plant space stands. */
function addRoofSnow(parts: Parts, room: RoomPlan, { plant, rooms }: Plan): void {
  const { inside, ceiling } = room
  const top = inside.to[1] + ceiling.thickness
  const overlaps = (block: Block) =>
    block.from[0] < inside.to[0] &&
    block.to[0] > inside.from[0] &&
    block.from[2] < inside.to[2] &&
    block.to[2] > inside.from[2]
  // There is no snow under another room.
  if (rooms.some((it) => it.inside.from[1] > inside.from[1] + 0.1 && overlaps(it.inside))) return
  const [x0, x1] = [
    inside.from[0] - reach(room, 'left') + 0.06,
    inside.to[0] + reach(room, 'right') - 0.06,
  ]
  const [z0, z1] = [
    inside.from[2] - reach(room, 'back') + 0.06,
    inside.to[2] + reach(room, 'front') - 0.03,
  ]
  const isOnRoof = plant !== null && plant.from[1] > inside.to[1] && overlaps(plant)
  const hole = isOnRoof
    ? {
        x0: Math.max(x0, plant.from[0] - PLANT_WALL),
        x1: Math.min(x1, plant.to[0] + PLANT_WALL),
        z0: Math.max(z0, plant.from[2] - PLANT_WALL),
        z1: Math.min(z1, plant.to[2] + 0.02),
      }
    : { x0: x1, x1, z0, z1 }
  for (const [a, b, c, d] of [
    [x0, hole.x0, z0, z1],
    [hole.x1, x1, z0, z1],
    [hole.x0, hole.x1, z0, hole.z0],
    [hole.x0, hole.x1, hole.z1, z1],
  ] as const) {
    if (b - a < 0.02 || d - c < 0.02) continue
    parts.add('snow', snowBlanket({ from: [a, 0, c], to: [b, 0, d] }, top, 0.14))
  }
}

import type { Point } from '../scene/geometry'
import { type Block, type Plan, type SpacePlan, VIEW_SIDES, type ViewSide } from './plan'

/** Something that one cannot look through: a part of a wall, or a ceiling with what is above it. */
interface Obstacle extends Block {
  /** Whether it is taken away with the front of the building. */
  isFront: boolean
  /** The height of the ceiling that it belongs to. `null` for a wall, which can be cut anywhere. */
  lid: number | null
  /** Whether that is the roof of a hall, which goes away when any floor is looked into. */
  isHall: boolean
}

/** What is in the picture of the building. */
export interface Shown {
  /** Where it is cut open. `null` when it has its roof. */
  cut: number | null
  isFrontClosed: boolean
}

/** What stands so close to a place does not hide it, because the place is on it. */
const CLOSE = 0.02

/** Everything of the building that can hide a place in it, in the coordinates of the plan. */
export function obstaclesIn({ rooms, hollows, floors, exterior }: Plan): Obstacle[] {
  const openFrom = Math.max(...rooms.map(({ inside }) => inside.to[2])) - openOf(exterior)
  return [...rooms, ...hollows].flatMap((space): Obstacle[] => {
    const { inside, ceiling, below, walls } = space
    const [from, to] = [inside.from, inside.to]
    const isHall = floors.some(({ base }) => base > from[1] + 1 && base < to[1])
    const sides = VIEW_SIDES.flatMap((side): Obstacle[] => {
      const wall = walls[side]
      if (!wall || wall.isOpen) return []
      const isFront = side === 'front' && !wall.isBetweenRooms
      return [{ ...wallOf(space, side, wall.thickness), isFront, lid: null, isHall: false }]
    })
    if (ceiling.thickness === 0) return sides
    const top = Math.min(to[1] + ceiling.thickness, below ?? Infinity)
    const isOpened = below === null && openFrom < to[2] && openFrom > -Infinity
    const edge = isOpened ? Math.max(from[2], openFrom) : to[2]
    const lid = { lid: to[1], isHall }
    return [
      ...sides,
      { from: [from[0], to[1], from[2]], to: [to[0], top, edge], isFront: false, ...lid },
      ...(isOpened
        ? [
            {
              from: [from[0], to[1], edge],
              to: [to[0], top, to[2]],
              isFront: true,
              ...lid,
            } as const,
          ]
        : []),
    ]
  })
}

const openOf = ({ roof }: Plan['exterior']): number => roof.beams?.open ?? 0

function wallOf({ inside: { from, to } }: SpacePlan, side: ViewSide, thickness: number): Block {
  switch (side) {
    case 'front':
      return { from: [from[0], from[1], to[2]], to: [to[0], to[1], to[2] + thickness] }
    case 'back':
      return { from: [from[0], from[1], from[2] - thickness], to: [to[0], to[1], from[2]] }
    case 'left':
      return { from: [from[0] - thickness, from[1], from[2]], to: [from[0], to[1], to[2]] }
    case 'right':
      return { from: [to[0], from[1], from[2]], to: [to[0] + thickness, to[1], to[2]] }
  }
}

/** Whether nothing of the building that is in the picture is between the eye and a place. */
export function canSee(
  eye: Point,
  at: Point,
  obstacles: readonly Obstacle[],
  { cut, isFrontClosed }: Shown,
): boolean {
  return obstacles.every((it) => {
    if (it.isFront && !isFrontClosed) return true
    if (it.lid !== null && cut !== null && (it.isHall || it.lid > cut - 0.1)) return true
    const top = it.lid === null && cut !== null ? Math.min(it.to[1], cut) : it.to[1]
    if (top <= it.from[1]) return true
    return !isCrossed(eye, at, it.from, [it.to[0], top, it.to[2]])
  })
}

/** Whether a line goes through a block. */
function isCrossed(a: Point, b: Point, from: Point, to: Point): boolean {
  let [enters, leaves] = [0, 1]
  for (const axis of [0, 1, 2] as const) {
    const [low, high] = [from[axis] + CLOSE, to[axis] - CLOSE]
    const step = b[axis] - a[axis]
    if (Math.abs(step) < 1e-9) {
      if (a[axis] <= low || a[axis] >= high) return false
      continue
    }
    const [s, t] = [(low - a[axis]) / step, (high - a[axis]) / step]
    enters = Math.max(enters, Math.min(s, t))
    leaves = Math.min(leaves, Math.max(s, t))
  }
  return leaves > enters
}

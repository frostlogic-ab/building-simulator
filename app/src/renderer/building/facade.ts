import { box, type Parts } from '../scene/geometry'
import type { EntrancePlan, SpacePlan, ViewSide } from './plan'
import { fill } from './surfaces'

/** A front of glass, from one end to the other, that stands before the floors at `z`. */
export interface Curtain {
  from: number
  to: number
  z: number
}

/** The fronts of the spaces of one storey. Those that lie side by side share one. */
export function curtainsOf(
  spaces: readonly SpacePlan[],
  isOpen: (space: SpacePlan) => boolean,
): Curtain[] {
  const curtains: Curtain[] = []
  const reach = (space: SpacePlan, side: ViewSide) => space.walls[side]?.thickness ?? 0
  const all = spaces
    .filter((space) => space.walls.front?.isFacade && isOpen(space))
    .map((space) => ({
      from: space.inside.from[0] - reach(space, 'left'),
      to: space.inside.to[0] + reach(space, 'right'),
      z: space.inside.to[2] + reach(space, 'front'),
    }))
    .sort((a, b) => a.from - b.from)
  for (const next of all) {
    const last = curtains.at(-1)
    if (last && Math.abs(last.z - next.z) < 0.05 && next.from - last.to < 0.5) {
      last.to = Math.max(last.to, next.to)
    } else {
      curtains.push({ ...next })
    }
  }
  return curtains
}

/** From one post to the next, as in the 3D design. */
const BAY = 1.53
/** One of so many bays has a wood panel, on another place on each floor. */
const PANEL_EVERY = 5
const RAIL = 0.95
/** What stands before the floors, and how far. */
const DEPTH = { from: 0.02, to: 0.22, glass: 0.12 }

/** One storey of glass, from the underside of its floor at `low` up to its ceiling at `top`. */
export function addCurtain(
  parts: Parts,
  { from, to, z }: Curtain,
  { low, base, top, storey }: { low: number; base: number; top: number; storey: number },
): void {
  const [near, far] = [z + DEPTH.from, z + DEPTH.to]
  const middle = z + DEPTH.glass
  fill(parts, 'roofing', { from: [from, low - 0.02, near], to: [to, base + 0.04, far] })
  const [bottom, height] = [base + 0.04, top - base - 0.04]
  const y = bottom + height / 2
  const bays = Math.max(1, Math.round((to - from) / BAY))
  const bay = (to - from - 0.07) / bays
  const at = (i: number) => from + 0.035 + i * bay
  for (let i = 0; i <= bays; i++) parts.add('frame', box(0.07, height, 0.16), [at(i), y, middle])
  parts.add('frame', box(to - from, 0.05, 0.14), [(from + to) / 2, base + RAIL, middle])
  parts.add('frame', box(to - from, 0.06, 0.14), [(from + to) / 2, top - 0.03, middle])
  fill(parts, 'glass', {
    from: [from, bottom, middle - 0.01],
    to: [to, top, middle + 0.01],
  })
  for (let i = storey % 2 === 0 ? 1 : 3; i < bays; i += PANEL_EVERY) {
    parts.add('plank', box(0.52, height, 0.05), [at(i + 0.5), y, middle + 0.02])
  }
}

/** The edge of the roof above a front of glass, up to the top of the wall around it. */
export function addRoofEdge(
  parts: Parts,
  { from, to, z }: Curtain,
  [low, high]: readonly [number, number],
): void {
  fill(parts, 'roofing', {
    from: [from, low, z + DEPTH.from],
    to: [to, high, z + DEPTH.to],
  })
}

const CANOPY = { out: 1.6, height: 3, thickness: 0.14 }

/** The roof over the doors into the building, with a lamp below it. */
export function addCanopy(parts: Parts, { side, from, to, at }: EntrancePlan, base: number): void {
  const width = Math.min(to - from + 0.6, Math.max(2.4, (to - from) * 0.52))
  const middle = (from + to) / 2
  const isAcross = side === 'front' || side === 'back'
  const out = side === 'front' || side === 'right' ? 1 : -1
  const place = (away: number, height: number) =>
    isAcross
      ? ([middle, height, at + out * away] as const)
      : ([at + out * away, height, middle] as const)
  const slab = (depth: number, high: number, long: number) =>
    isAcross ? box(long, high, depth) : box(depth, high, long)
  const y = base + CANOPY.height
  parts.add(
    'roofing',
    slab(CANOPY.out, CANOPY.thickness, width),
    place(CANOPY.out / 2, y + CANOPY.thickness / 2),
  )
  parts.add('street', slab(0.06, 0.03, width * 0.6), place(CANOPY.out * 0.55, y - 0.01))
}

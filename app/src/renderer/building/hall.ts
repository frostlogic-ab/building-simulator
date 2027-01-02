import type { Parts } from '../scene/geometry'
import type { Curtain } from './facade'
import type { Block, EntrancePlan, Opening, SpacePlan } from './plan'
import type { Place } from './shell'
import { fill } from './surfaces'

/** The beams of glued wood, and the thinner ones that lie across them. From the 3D design. */
const BEAM = { width: 0.22, height: 0.7 }
const PURLIN = { width: 0.1, height: 0.18, spacing: 1.1 }
/** How far what hangs from the roof must stay below it. */
export const BELOW_BEAMS = BEAM.height + 0.06

/**
 * The wood that carries the roof of a hall, under its ceiling. The thin beams can only be seen from
 * above, in front of `openFrom`, where the roof is taken away.
 */
export function addBeams(
  parts: Parts,
  spaces: readonly SpacePlan[],
  spacing: number,
  openFrom: number,
): void {
  for (const { from, to } of mergedOf(spaces.map(({ inside }) => inside))) {
    const top = to[1]
    const count = Math.max(1, Math.round((to[0] - from[0]) / spacing))
    const width = to[0] - from[0] - BEAM.width - 0.04
    for (let i = 0; i <= count; i++) {
      const x = from[0] + 0.02 + (i * width) / count
      fill(parts, 'glulam', {
        from: [x, top - BEAM.height, from[2]],
        to: [x + BEAM.width, top - 0.002, to[2] - 0.05],
      })
    }
    for (let z = Math.max(from[2], openFrom) + 0.1; z < to[2] - 0.2; z += PURLIN.spacing) {
      fill(parts, 'glulam', {
        from: [from[0], top - PURLIN.height, z],
        to: [to[0], top - 0.004, z + PURLIN.width],
      })
    }
  }
}

/** One block for all of them where they fill it, apart from the thin gaps between them. */
export function mergedOf(blocks: readonly Block[]): Block[] {
  const [first] = blocks
  if (!first) return []
  const all = blocks.reduce(
    ({ from: a, to: b }, { from, to }): Block => ({
      from: [Math.min(a[0], from[0]), Math.min(a[1], from[1]), Math.min(a[2], from[2])],
      to: [Math.max(b[0], to[0]), Math.max(b[1], to[1]), Math.max(b[2], to[2])],
    }),
    first,
  )
  const areaOf = ({ from, to }: Block) => (to[0] - from[0]) * (to[2] - from[2])
  const covered = blocks.reduce((sum, block) => sum + areaOf(block), 0)
  return covered > 0.97 * areaOf(all) ? [all] : [...blocks]
}

/** From one post of a shop window to the next. */
const BAY = 2.02
/** How high the glass goes, where the front is so much higher. */
const [GLASS, ABOVE_GLASS] = [4.5, 1]

/** Glass from the floor up, with boards above it up to the edge of the roof. */
export function addShopFront(
  parts: Parts,
  { from, to, z }: Curtain,
  { base, head, top }: { base: number; head: number; top: number },
): void {
  const high = Math.max(head, Math.min(base + GLASS, top - ABOVE_GLASS))
  const [near, far] = [z + 0.01, z + 0.16]
  const bays = Math.max(1, Math.round((to - from) / BAY))
  for (let i = 0; i <= bays; i++) {
    const x = from + (i * (to - from - 0.08)) / bays
    fill(parts, 'frame', { from: [x, base, near], to: [x + 0.08, high, far] })
  }
  for (const y of [base, base + 2.86, high - 0.09]) {
    if (y + 0.09 > high + 0.001) continue
    fill(parts, 'frame', { from: [from, y, near], to: [to, y + 0.09, far] })
  }
  fill(parts, 'glass', { from: [from, base, z + 0.05], to: [to, high, z + 0.07] })
  fill(parts, 'plank', { from: [from, high, z + 0.002], to: [to, top, z + 0.12] })
  fill(parts, 'roofing', {
    from: [from - 0.02, top, z - 0.3],
    to: [to + 0.02, top + 0.04, z + 0.15],
  })
}

const PORCH = { out: 2.7, height: 3, thickness: 0.18, post: 0.14 }

/** A roof of wood over the doors into the building, on two posts. */
export function addPorch(parts: Parts, { side, from, to, at }: EntrancePlan, base: number): void {
  const isAcross = side === 'front' || side === 'back'
  const out = side === 'front' || side === 'right' ? 1 : -1
  const block = (
    along: readonly [number, number],
    height: readonly [number, number],
    away: readonly [number, number],
  ): Block => {
    const ends = [at + out * away[0], at + out * away[1]] as const
    const [a, b] = [Math.min(...ends), Math.max(...ends)]
    return isAcross
      ? { from: [along[0], height[0], a], to: [along[1], height[1], b] }
      : { from: [a, height[0], along[0]], to: [b, height[1], along[1]] }
  }
  const [start, end] = [from - 0.3, to + 0.3]
  const low = base + PORCH.height
  const top = low + PORCH.thickness
  fill(parts, 'glulam', block([start, end], [low, top], [0, PORCH.out]))
  fill(
    parts,
    'roofing',
    block([start - 0.03, end + 0.03], [top, top + 0.05], [0, PORCH.out + 0.03]),
  )
  for (const along of [start + 0.1, end - 0.1 - PORCH.post]) {
    const away = [PORCH.out - 0.1 - PORCH.post, PORCH.out - 0.1] as const
    fill(parts, 'glulam', block([along, along + PORCH.post], [base - 0.1, low], away))
  }
  const lamps = Math.max(1, Math.round((to - from) / 2))
  for (let i = 0; i < lamps; i++) {
    const middle = from + ((i + 0.5) * (to - from)) / lamps
    fill(parts, 'street', block([middle - 0.03, middle + 0.03], [low - 0.02, low], [0.6, 2]))
  }
}

/** How many parts the door for the goods folds into. */
const PANELS = 5

/** A door that rolls up under the ceiling, with soft pads around it that close to a lorry. */
export function addGoodsDoor(
  parts: Parts,
  { from, to, sill, head }: Opening,
  place: Place,
  thickness: number,
  isOpen: boolean,
): void {
  const pad: [number, number] = [thickness, thickness + 0.3]
  for (const along of [
    [from - 0.16, from],
    [to, to + 0.16],
  ] as [number, number][]) {
    fill(parts, 'black', place(along, [sill, head + 0.25], pad))
    fill(parts, 'galvanised', place(along, [sill, head], [-0.06, 0]))
  }
  fill(parts, 'black', place([from, to], [head, head + 0.25], pad))
  const high = (head - sill) / PANELS
  for (let i = 0; i < PANELS; i++) {
    // Open, they lie behind each other above the door.
    const [low, depth]: [number, [number, number]] = isOpen
      ? [head - 0.2 - i * 0.02, [-0.12 - i * 0.09, -0.07 - i * 0.09]]
      : [sill + i * high, [thickness * 0.4, thickness * 0.4 + 0.05]]
    fill(parts, 'galvanised', place([from, to], [low, low + (isOpen ? 0.3 : high - 0.012)], depth))
  }
}

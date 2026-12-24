import { Parts, type Point } from '../scene/geometry'
import type { MaterialName } from '../scene/materials'
import { type Block, blockOnStage, type ExteriorPlan, toStage } from './plan'
import { fill, prism } from './surfaces'

/** How much higher the middle of a gable roof, or the high side of a shed roof, is. */
const SLOPE = { gable: 0.5, shed: 0.16 }
/** How far a sloping roof goes on beyond the walls. */
const EAVES = 0.45
const THICKNESS = 0.18
const SNOW = 0.13

/**
 * A sloping roof on `block`, whose height is where it stands. `wall` is what closes it at its ends.
 * It follows the real directions, whichever side of the building is cut open.
 */
export function addSlopingRoof(
  parts: Parts,
  snow: Parts,
  block: Block,
  shape: Exclude<ExteriorPlan['roof']['shape'], 'flat'>,
  { wall, cover, turns }: { wall: MaterialName; cover: MaterialName; turns: number },
): void {
  const { from, to } = blockOnStage(block, turns)
  const [low, west, east] = [from[1], from[0], to[0]]
  // In the stage, z is to the south.
  const [north, south] = [from[2], to[2]]
  const slope = SLOPE[shape]
  const middle = (north + south) / 2
  const top = shape === 'gable' ? ((south - north) / 2) * slope : (south - north) * slope
  const place = ([z, y]: readonly [number, number], x: number): Point =>
    toStage([x, y, z], (4 - turns) % 4)

  const ridge = shape === 'gable' ? middle : north
  const attic = [[north, low], [south, low], [ridge, low + top] as const] as const
  parts.add(wall, prism(attic, [west, east], place))

  /** A sheet along the slope from its high end at `a` to its low one at `b`. */
  const sheet = (a: number, b: number, raised: number, thick: number, inset: number) => {
    const heightAt = (z: number) => low + top - Math.abs(z - ridge) * slope + raised
    const section = [
      [a, heightAt(a)],
      [b, heightAt(b)],
      [b, heightAt(b) + thick],
      [a, heightAt(a) + thick],
    ] as const
    return prism(section, [west - EAVES + inset, east + EAVES - inset], place)
  }
  const sides: readonly (readonly [number, number])[] =
    shape === 'gable'
      ? [
          [middle, north - EAVES],
          [middle, south + EAVES],
        ]
      : [[north, south + EAVES]]
  for (const [high, end] of sides) {
    parts.add(cover, sheet(high, end, 0, THICKNESS, 0))
    const short = end + Math.sign(high - end) * 0.08
    snow.add('snow', sheet(high, short, THICKNESS, SNOW, 0.08))
  }
}

/** What a flat roof is covered with, between the walls around it. */
export function addCover(parts: Parts, cover: MaterialName, pieces: readonly Block[]): void {
  for (const { from, to } of pieces) {
    fill(parts, cover, { from, to: [to[0], from[1] + 0.03, to[2]] })
  }
}

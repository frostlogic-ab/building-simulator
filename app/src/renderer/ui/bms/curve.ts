import type { CurvePoint, HeatingCurve } from '../../../shared/bms-api'
import { formatNumber } from '../format'

/** The outdoor temperatures that the picture shows, in °C. */
export const COLDEST = -20
export const MILDEST = 20
/** The water that it shows at least, in °C. */
const COOL = 20
const HOT = 70

/** The curve from the mildest to the coldest outdoor temperature that the picture shows. */
export function visibleLine({ line }: HeatingCurve): CurvePoint[] {
  const corners = line.filter(({ outdoor_c: it }) => it > COLDEST && it < MILDEST)
  return [
    { outdoor_c: MILDEST, supply_c: supplyAt(line, MILDEST) },
    ...corners.toReversed(),
    { outdoor_c: COLDEST, supply_c: supplyAt(line, COLDEST) },
  ]
}

/** The coolest and the hottest water that the picture shows. */
export function waterRange({ line, now }: HeatingCurve): { from: number; to: number } {
  const all = [...line, ...(now ? [now] : [])].map(({ supply_c: it }) => it)
  return { from: Math.min(COOL, ...all), to: Math.max(HOT, ...all) }
}

/** For example "48 °C water at −6 °C". Empty until the weather station has answered. */
export function placeInWords({ now }: HeatingCurve): string {
  if (!now) return ''
  return `${formatNumber(now.supply_c)} °C water at ${formatNumber(now.outdoor_c)} °C`
}

/** How warm the water is at `outdoor`, on the straight line between two corners. */
function supplyAt(line: readonly CurvePoint[], outdoor: number): number {
  const after = line.find(({ outdoor_c: it }) => it >= outdoor)
  const before = line.findLast(({ outdoor_c: it }) => it < outdoor)
  if (!before || !after) return (before ?? after)?.supply_c ?? COOL
  const share = (outdoor - before.outdoor_c) / (after.outdoor_c - before.outdoor_c)
  return before.supply_c + share * (after.supply_c - before.supply_c)
}

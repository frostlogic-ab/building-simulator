import type { CarPark } from '../../shared/api'
import { box, cylinder, type Parts, type Pieces, type Point, roundedBox } from '../scene/geometry'
import { pieceOf, type Furniture } from './furniture'
import type { EntrancePlan, ViewSide } from './plan'
import { randomFrom } from './random'
import { wordsOn } from './signs'
import { trolley } from './store-furniture'
import { car, CAR_PAINTS, line, lorry, LORRY } from './vehicles'

/** A piece of ground with asphalt on it, seen from above. */
export interface Lot {
  x0: number
  x1: number
  z0: number
  z1: number
}

/** The edges of a building with the ground in front of its side. */
export type Site = Lot

/** A side of a building, to put things in front of it. */
interface Side {
  /** From the outside of the wall, so far outwards, and along the wall in the plan. */
  at: (out: number, along: number, height?: number) => Point
  /** What is along x is turned like this to go away from the wall. */
  turn: number
  isAlongX: boolean
}

function sideOf({ x0, x1, z0 }: Site, side: ViewSide): Side {
  switch (side) {
    case 'right':
      return { at: (out, z, y = 0) => [x1 + out, y, z], turn: 0, isAlongX: false }
    case 'back':
      return { at: (out, x, y = 0) => [x, y, z0 - out], turn: Math.PI / 2, isAlongX: true }
    // Nothing can stand in front of the side that is cut open.
    case 'front':
    case 'left':
      return { at: (out, z, y = 0) => [x0 - out, y, z], turn: Math.PI, isAlongX: false }
  }
}

/** The asphalt lies so much above the ground around it, and below the floor of the building. */
const ASPHALT = { from: -0.3, to: -0.022 }
/** What is free between the asphalt and the edge of the ground. */
export const MARGIN = 0.8

/** A place for a car, and from one row of them to the next one on the other side of the way. */
const BAY = { long: 4.9, wide: 2.75, line: 0.1 }
const WAY = 6.2
/** People walk here, between the wall and the first row. */
const WALK = 3.7
const SHELTER = { deep: 2.4, long: 4.4, height: 2.1, out: 1 }
const PILLAR = { width: 1.9, height: 5.6, depth: 0.34, out: 2.2, behind: 1.3 }

/** Where a car park is, `width` metres wide, along the whole side of the building. */
export function carParkLot(site: Site, side: ViewSide, width: number): Lot {
  const out = width - MARGIN
  if (side === 'back') return { x0: site.x0, x1: site.x1, z0: site.z0 - out, z1: site.z0 }
  return side === 'right'
    ? { x0: site.x1, x1: site.x1 + out, z0: site.z0, z1: site.z1 }
    : { x0: site.x0 - out, x1: site.x0, z0: site.z0, z1: site.z1 }
}

/** Where a lorry turns in front of a door. It goes on to the front, where the street is. */
export function yardLot(site: Site, { side, from, to }: EntrancePlan, width: number): Lot {
  const out = width - MARGIN
  const middle = (from + to) / 2
  const along = [middle - 5.4, side === 'back' ? middle + 5.4 : site.z1] as const
  if (side === 'back') return { x0: along[0], x1: along[1], z0: site.z0 - out, z1: site.z0 }
  return side === 'right'
    ? { x0: site.x1, x1: site.x1 + out, z0: along[0], z1: along[1] }
    : { x0: site.x0 - out, x1: site.x0, z0: along[0], z1: along[1] }
}

export function addAsphalt(parts: Parts, { x0, x1, z0, z1 }: Lot): void {
  const { from, to } = ASPHALT
  const at: Point = [(x0 + x1) / 2, (from + to) / 2, (z0 + z1) / 2]
  parts.add('asphalt', box(x1 - x0, to - from, z1 - z0), at)
}

/** How far a place is from a lot. It is 0 on it. */
export const awayFromLot = ({ x0, x1, z0, z1 }: Lot, x: number, z: number): number =>
  Math.hypot(Math.max(0, x0 - x, x - x1), Math.max(0, z0 - z, z - z1))

/** How far a place on a lot is from its edges, apart from the one where the ground is cut. */
export const insideLot = ({ x0, x1, z0 }: Lot, x: number, z: number): number =>
  Math.min(x - x0, x1 - x, z - z0)

const standing = ({ kind, make }: Furniture) => pieceOf(kind, make ?? (() => undefined))

/**
 * Cars in their places, and what else is in a car park. Nothing stands at `way`, where people walk to
 * the doors. What is there is the same every time.
 */
export function addCarPark(
  parts: Parts,
  pieces: Pieces,
  site: Site,
  side: ViewSide,
  { width_m: width, cars, trolley_shelter: hasShelter, sign_pillar: pillar }: CarPark,
  way: { middle: number; width: number } | null,
): void {
  const { at, turn, isAlongX } = sideOf(site, side)
  const [start, end] = isAlongX ? [site.x0, site.x1] : [site.z0, site.z1]
  const random = randomFrom(11)
  const outer = width - MARGIN - 0.3 - BAY.long / 2
  const inner = outer - BAY.long - WAY
  const rows = inner - BAY.long / 2 > WALK ? [outer, inner] : [outer]
  const places: { out: number; along: number; isOuter: boolean }[] = []
  for (const out of rows) {
    let isLineDrawn = false
    for (let along = end - 0.5 - BAY.wide / 2; along - BAY.wide / 2 > start; along -= BAY.wide) {
      const isWay = way && Math.abs(along - way.middle) < way.width / 2 + BAY.wide / 2
      if (isWay) {
        isLineDrawn = false
        continue
      }
      const edges = isLineDrawn ? [-1] : [1, -1]
      for (const edge of edges) {
        const [x, , z] = at(out, along + (edge * BAY.wide) / 2)
        parts.add('white', line(BAY.long, BAY.line), [x, -0.014, z], [0, turn, 0])
      }
      isLineDrawn = true
      places.push({ out, along, isOuter: out === outer })
    }
  }
  const order = places.map((place) => ({ place, by: random() })).sort((a, b) => a.by - b.by)
  order.slice(0, cars).forEach(({ place: { out, along, isOuter } }, i) => {
    const paint = CAR_PAINTS[i % CAR_PAINTS.length] ?? 'silverPaint'
    // Nobody stands quite straight, and some have backed in.
    const around = (isOuter !== random() > 0.8 ? Math.PI : 0) + random(-0.03, 0.03)
    const spot = at(out + random(-0.15, 0.15), along + random(-0.12, 0.12), -0.02)
    pieces.add(standing(car(Math.floor(random() * 2), paint)), spot, turn + around)
  })

  if (hasShelter) {
    const middle = way ? way.middle - way.width / 2 - SHELTER.long / 2 - 3 : (start + end) / 2
    const center = SHELTER.out + SHELTER.deep / 2
    for (const aside of [-1, 1]) {
      for (const along of [-1, 1]) {
        const post = at(
          center + aside * (SHELTER.deep / 2 - 0.15),
          middle + along * (SHELTER.long / 2 - 0.2),
          SHELTER.height / 2,
        )
        parts.add('frame', box(0.07, SHELTER.height, 0.07), post)
      }
    }
    const [deep, long] = [SHELTER.deep, SHELTER.long]
    const roof = (height: number, more: number) =>
      isAlongX ? box(long + more, height, deep + more) : box(deep + more, height, long + more)
    parts.add('glulam', roof(0.08, 0), at(center, middle, SHELTER.height + 0.04))
    parts.add('roofing', roof(0.05, 0.06), at(center, middle, SHELTER.height + 0.1))
    for (const aside of [-0.5, 0.5]) {
      for (let i = 0; i < 8; i++) {
        const along = middle + SHELTER.long / 2 - 0.7 - i * 0.28
        pieces.add(standing(trolley), at(center + aside, along, -0.02), isAlongX ? Math.PI / 2 : 0)
      }
    }
  }
  // Posts that keep the cars away from the doors
  if (way) {
    for (const aside of [-1.5, -0.5, 0.5, 1.5]) {
      const post = at(1.6 + 1.4, way.middle + (aside * way.width) / 3, 0.42)
      parts.add('steel', cylinder(0.08, 0.86, 16), post)
    }
  }
  if (pillar) {
    const [x, , z] = at(PILLAR.out, end - PILLAR.behind)
    const { width: wide, height, depth } = PILLAR
    parts.add('dark', roundedBox(wide, height, depth, 0.04), [x, height / 2, z])
    for (const [facing, out] of [
      [0, depth / 2 + 0.004],
      [Math.PI, -depth / 2 - 0.004],
    ] as const) {
      parts.add('litSign', wordsOn(pillar.name, wide - 0.16), [x, 4.5, z + out], [0, facing, 0])
      if (pillar.hours) {
        parts.add('litSign', wordsOn(pillar.hours, wide - 0.4), [x, 3.6, z + out], [0, facing, 0])
      }
    }
  }
}

/** A lorry with its back at the door. It needs that much room in front of it. */
export const LORRY_ROOM = LORRY + 1

export function addLorry(pieces: Pieces, site: Site, { side, from, to }: EntrancePlan): void {
  const { at, turn } = sideOf(site, side)
  pieces.add(standing(lorry), at(0.34, (from + to) / 2, -0.02), turn)
}

/** Where the lamps of a car park stand: at its outer edge, and where people walk. */
export function carParkLamps(
  site: Site,
  side: ViewSide,
  width: number,
  way: { middle: number } | null,
): Point[] {
  const { at, isAlongX } = sideOf(site, side)
  const [start, end] = isAlongX ? [site.x0, site.x1] : [site.z0, site.z1]
  const middle = way?.middle ?? (start + end) / 2
  return [
    at(3.3, Math.min(end - 3, middle + 4.5)),
    at(width - MARGIN - 0.25, middle - 2.6),
    at(3.3, Math.max(start + 2, middle - 13)),
  ]
}

import type { Position } from '../../shared/api'
import type { Port } from '../equipment/model'
import { clip } from '../equipment/parts/shapes'
import { lengthOf, type Parts, pipe, type Point, roundCorners } from '../scene/geometry'
import { type Block, fromStage, type Plan, siteOf, toStage } from './plan'
import { BESIDE, rockUnder } from './surroundings'

/** How far from the middle a thin pipe bends, in metres, and a duct, in radii. */
const [PIPE_BEND, DUCT_BEND] = [0.05, 1.75]

/** Two places this close to each other are the same one, in metres. */
const SAME = 0.002
/** How far a pipe goes straight out of equipment that is not where its route expects it. */
const OUT = 0.15

/** The coldest pipes are not the thinnest ones: from this diameter on, a pipe is insulated. */
const INSULATED_FROM = 0.015
/** The insulation is as thick as the pipe is wide, within these limits, as in the core. */
const [THINNEST, THICKEST] = [0.02, 0.1]
/** Around a duct as many sides as it has itself. */
const DUCT_SIDES = 40
/** The fewest and the most sides of a pipe. A store has kilometres of thin ones, which look as round with few. */
const [FEWEST_SIDES, MOST_SIDES] = [12, 20]
/** A pipe is thin below this radius in metres, and then turns in fewer steps too. */
const [THIN, THIN_STEPS] = [0.02, 5]
/** What is left bare where a pipe joins equipment, and from one clip to the next. */
const [BARE, CLIPS] = [0.06, 1.2]

type Vector = [number, number, number]

const add = (a: Point, b: Point, times = 1): Vector => [
  a[0] + b[0] * times,
  a[1] + b[1] * times,
  a[2] + b[2] * times,
]

export const pointOf = ({ x_m: east, y_m: north, z_m: up }: Position): Point => [east, up, -north]

/** Which way `b` is from `a`, and how far. */
export function direction(a: Point, b: Point): [Point, number] {
  const length = Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2])
  if (length === 0) return [[1, 0, 0], 0]
  return [[(b[0] - a[0]) / length, (b[1] - a[1]) / length, (b[2] - a[2]) / length], length]
}

/** The same line without the points that lie on it or on top of each other. It never goes back. */
export function tidyRoute(route: readonly Point[]): Point[] {
  const tidy: Point[] = []
  for (const point of route) {
    let [before, last] = [tidy.at(-2), tidy.at(-1)]
    if (last && direction(last, point)[1] <= 1e-4) continue
    while (before && last && isOnLine(before, last, point)) {
      tidy.pop()
      ;[before, last] = [tidy.at(-2), tidy.at(-1)]
    }
    if (!last || direction(last, point)[1] > 1e-4) tidy.push(point)
  }
  return tidy
}

/** Whether the line does not turn at `b`, or goes back there. */
function isOnLine(a: Point, b: Point, c: Point): boolean {
  const [[p], [q]] = [direction(a, b), direction(b, c)]
  return Math.abs(p[0] * q[0] + p[1] * q[1] + p[2] * q[2]) > 1 - 1e-9
}

/**
 * Lets a route begin at a port. The route only knows about where that is, so its first pieces are
 * moved sideways, as far as the next bend each way. That makes no corner that was not there.
 */
function beginAt(route: readonly Point[], port: Port | undefined): Point[] {
  const [first, next] = route
  if (!port || !first || !next) return [...route]
  const [towards] = direction(first, next)
  const leaves = port.towards.reduce((sum, it, axis) => sum + it * (towards[axis] ?? 0), 0)
  // It first goes straight out of equipment that it would leave at another side.
  return leaves > 0.9
    ? movedTo(route, port.at)
    : [port.at, ...movedTo(route, add(port.at, port.towards, OUT))]
}

/** The same route from another place, with all its pieces still along the axes. */
function movedTo(route: readonly Point[], start: Point): Point[] {
  const moved = route.map(([x, y, z]): Vector => [x, y, z])
  const [first, last] = [route[0], route.at(-1)]
  if (!first || !last) return moved
  for (const axis of [0, 1, 2] as const) {
    const bend = route.findIndex((point) => Math.abs(point[axis] - first[axis]) > SAME)
    for (const point of moved.slice(0, bend < 0 ? undefined : bend)) point[axis] = start[axis]
  }
  // Where it never bends that way, it does so at its end.
  for (const axis of [0, 1, 2] as const) {
    const end: Vector = [...(moved.at(-1) ?? last)]
    if (Math.abs(end[axis] - last[axis]) < 1e-6) continue
    end[axis] = last[axis]
    moved.push(end)
  }
  return moved
}

/**
 * The route of a duct or a pipe on the stage, from the one in the building file. It starts and ends
 * at the ports of the equipment that it joins, wherever that is now.
 */
export function routeOnStage(
  route: readonly Position[],
  start: Port | undefined,
  end: Port | undefined,
): Point[] {
  const begun = beginAt(route.map(pointOf), start)
  return tidyRoute(beginAt(begun.toReversed(), end).toReversed())
}

/** How deep a pipe in the ground lies at least. It is seen from where the ground ends. */
const DEPTH = -1.1

/**
 * The way of a pipe in the ground, from far away to `end` on the stage. It lies where the ground is
 * cut open along the front of the building, so that it can be seen, and then goes in. One pipe lies
 * `under` metres below another.
 */
export function routeInGround(end: Point, plan: Plan, under: number): Point[] {
  const { from, to } = siteOf(plan)
  const [x, y, z] = fromStage(end, plan.turns)
  const isLeft = x - from[0] <= to[0] - x
  const depth = Math.min(y, DEPTH - under)
  const route: Point[] = [
    [isLeft ? from[0] - BESIDE : to[0] + BESIDE, depth, to[2]],
    [x, depth, to[2]],
    [x, depth, z],
    [x, y, z],
  ]
  return tidyRoute(route.map((at) => toStage(at, plan.turns)))
}

/** The pipes to the boreholes lie this far above the rock, and the one back under the other. */
const [ABOVE_ROCK, BACK_UNDER] = [0.7, 0.25]
/** How far in front of the cut they are, or the soil would hide them. The one back is behind. */
const [IN_FRONT, BEHIND] = [0.2, 0.06]
/** From the middle of a borehole to each of its pipes, and to the next hole that fits at the end. */
const [ASIDE, FROM_END] = [0.085, 1]
/** Where the holes begin under the pipes, and how deep they are drawn. There the haze hides them. */
const [UNDER_PIPES, DRAWN] = [0.2, 9]

/** A piece of a pipe, and the share of the water in it. */
export interface Share {
  route: Point[]
  share: number
}

/** The pipes of boreholes where the ground is cut open, on the stage. */
export interface InRock {
  /** From the building to the boreholes, and back to it. */
  there: Share[]
  back: Share[]
  /** The middle of each hole, from its top down. */
  holes: [Point, Point][]
  /** The water in them: down on one side, and up on the other. */
  down: Point[][]
  up: Point[][]
}

/** How far from the ceiling and from the wall a pipe is that goes down through a room. */
const [FROM_CEILING, FROM_WALL] = [0.2, 0.14]

/**
 * The way of a pipe from a place down into the room below it, in the directions of the plan. It goes
 * along under the ceiling to the nearest wall, so that it does not stand in the middle of the room.
 */
function besideWall(at: Point, { rooms }: Plan): Point[] {
  const [x, y, z] = at
  const isBelow = ({ from, to }: Block) =>
    x > from[0] && x < to[0] && z > from[2] && z < to[2] && to[1] < y
  const [room] = rooms
    .map(({ inside }) => inside)
    .filter(isBelow)
    .toSorted((a, b) => b.to[1] - a.to[1])
  if (!room) return [at]
  const { from, to } = room
  const high = to[1] - FROM_CEILING
  const walls: [away: number, end: Point][] = [
    [x - from[0], [from[0] + FROM_WALL, high, z]],
    [to[0] - x, [to[0] - FROM_WALL, high, z]],
    [z - from[2], [x, high, from[2] + FROM_WALL]],
    [to[2] - z, [x, high, to[2] - FROM_WALL]],
  ]
  const [nearest] = walls.toSorted(([a], [b]) => a - b)
  return [at, [x, high, z], ...(nearest ? [nearest[1]] : [])]
}

/**
 * Boreholes in a row under the front of a building, where the ground is cut open. There are `count` of
 * them, each `apart` metres from the next one, or fewer when the ground that is drawn ends before
 * that. The water leaves the building at `from` and comes back at `to`.
 */
export function boreholesInGround(
  { from, to }: { from: Point; to: Point },
  plan: Plan,
  count: number,
  apart: number,
): InRock {
  const site = siteOf(plan)
  const front = site.to[2]
  const length = site.to[0] - site.from[0] + 2 * (BESIDE - FROM_END)
  const drawn = Math.max(1, Math.min(count, Math.floor(length / apart) + 1))
  const middle = (site.from[0] + site.to[0]) / 2
  const places = Array.from({ length: drawn }, (_, i) => middle + (i - (drawn - 1) / 2) * apart)
  const rock = rockUnder(plan)
  const high = rock + ABOVE_ROCK
  const low = high - BACK_UNDER
  const onStage = (route: readonly Point[]) => route.map((at) => toStage(at, plan.turns))

  /** One pipe along the row, in pieces: each carries the water of all holes that are further on. */
  const along = (end: Point, y: number, z: number, aside: number): Share[] => {
    const [x, top, behind] = fromStage(end, plan.turns)
    const down = besideWall([x, top, behind], plan)
    const [inwards, , back] = down.at(-1) ?? [x, top, behind]
    const riser: Point[] = [...down, [inwards, y, back], [inwards, y, z]]
    const holes = places.map((at) => at + aside)
    const sides = [
      holes.filter((at) => at >= inwards),
      holes.filter((at) => at < inwards).toReversed(),
    ]
    const pieces = sides.flatMap((side) =>
      side.map((at, i): Share => ({
        route: onStage([
          [side[i - 1] ?? inwards, y, z],
          [at, y, z],
        ]),
        share: (side.length - i) / drawn,
      })),
    )
    return [{ route: tidyRoute(onStage(riser)), share: 1 }, ...pieces]
  }
  const top = low - UNDER_PIPES
  const bottom = rock - DRAWN
  const leg = (x: number, y: number, z: number): Point[] =>
    onStage([
      [x, y, z],
      [x, top, z],
      [x, top, front + BEHIND],
      [x, bottom, front + BEHIND],
    ])
  return {
    there: along(from, high, front + IN_FRONT, -ASIDE),
    back: along(to, low, front + BEHIND, ASIDE).map(({ route, share }) => ({
      route: route.toReversed(),
      share,
    })),
    holes: places.map((x) => [
      toStage([x, top, front], plan.turns),
      toStage([x, bottom, front], plan.turns),
    ]),
    down: places.map((x) => tidyRoute(leg(x - ASIDE, high, front + IN_FRONT))),
    up: places.map((x) => tidyRoute(leg(x + ASIDE, low, front + BEHIND)).toReversed()),
  }
}

/** The foam around a pipe with cold refrigerant, in metres. Real foam for it is as thick, whatever the pipe. */
export const FOAM = 0.019

/** How thick the insulation of a pipe with this radius is, in metres. A thin pipe has none. */
export const insulationOf = (radius: number): number =>
  2 * radius < INSULATED_FROM ? 0 : Math.min(THICKEST, Math.max(THINNEST, 2 * radius))

/** From the corner to where the bend of a pipe begins, so that its insulation fits around it. */
export const bendOf = (radius: number, insulation = insulationOf(radius)): number =>
  Math.max(PIPE_BEND, 1.6 * (radius + insulation))

/** The route without so many metres at both ends, as far as its first and last pieces allow that. */
function shortened(route: readonly Point[], by: number): Point[] {
  const cut = (line: readonly Point[]): Point[] => {
    const [first, next, ...others] = line
    if (!first || !next) return [...line]
    const [towards, length] = direction(first, next)
    return [add(first, towards, Math.min(by, length * 0.6)), next, ...others]
  }
  return cut(cut(route).toReversed()).toReversed()
}

/** How many sides a pipe has, and how many steps each of its bends. Without a number, that is the usual. */
const sidesOf = (radius: number): number =>
  Math.min(MOST_SIDES, Math.max(FEWEST_SIDES, 2 * Math.round(4 + 200 * radius)))

const stepsOf = (radius: number): number | undefined => (radius < THIN ? THIN_STEPS : undefined)

/**
 * A copper pipe along its route, cut open to show the water, with its insulation, its clips, and a
 * mark for which one it is. `insulated` is how thick that is, in metres. With `false` it is bare, however
 * thick it is, and with `true` its insulation is that of a pipe with water.
 */
export function addPipe(
  parts: Parts,
  route: readonly Point[],
  radius: number,
  mark: 'red' | 'blue' | null = null,
  insulated: boolean | number = true,
): void {
  const insulation =
    typeof insulated === 'number' ? insulated : insulated ? insulationOf(radius) : 0
  const bend = typeof insulated === 'number' ? bendOf(radius, insulated) : bendOf(radius)
  const outside = radius + insulation
  const sides = sidesOf(outside)
  const line = roundCorners(route, bend, stepsOf(outside))
  parts.add('cutCopper', pipe(line, radius, 0, sidesOf(radius)))
  const covered = shortened(route, BARE)
  if (insulation > 0 && lengthOf(route) > 4 * BARE) {
    parts.add('cutInsulation', pipe(roundCorners(covered, bend), outside, 0, sides))
  }
  covered.slice(1).forEach((to, i) => {
    const from = covered[i] ?? to
    const [towards, length] = direction(from, to)
    const free = length - 2 * bend
    if (free < 0.2) return
    const clips = Math.max(1, Math.round(free / CLIPS))
    for (let k = 0; k < clips; k++) {
      const at = add(from, towards, bend + (free * (k + 0.5)) / clips)
      addRing(parts, 'galvanised', outside, 0.002, 0.018, at, towards, sides)
    }
  })
  if (!mark) return
  // Red is the hot supply and blue is the return, as on real pipes.
  for (const line of [route, route.toReversed()]) {
    const [first, next] = line
    if (!first || !next) continue
    const [towards, length] = direction(first, next)
    const at = add(first, towards, Math.min(0.12, length / 2))
    const inside = insulation > 0 ? outside : radius
    addRing(parts, mark, inside, 0.0025, 0.04, at, towards, sides)
  }
}

/**
 * A round duct with its joints. Where it starts at a unit with a fan, a soft sleeve keeps the shaking of
 * the unit out of it.
 */
export function addDuct(
  parts: Parts,
  route: readonly Point[],
  radius: number,
  isAtFan = true,
): void {
  const bend = ductBend(radius)
  parts.add('galvanised', pipe(route, radius, bend, DUCT_SIDES))
  const [start, next] = route
  if (start && next && isAtFan) {
    const [towards] = direction(start, next)
    addRing(parts, 'galvanised', radius, 0.05, 0.02, add(start, towards, 0.01), towards)
    addRing(parts, 'black', radius, 0.012, 0.075, add(start, towards, 0.06), towards)
    for (const at of [0.02, 0.1]) {
      addRing(parts, 'steel', radius, 0.015, 0.012, add(start, towards, at), towards)
    }
  }
  route.slice(1).forEach((end, i) => {
    const from = route[i] ?? end
    const [towards, length] = direction(from, end)
    const [first, last] = [i === 0 ? 0.14 : bend, i === route.length - 2 ? 0.02 : bend]
    const free = length - first - last
    if (free < 0.02) return
    // The joint after each bend, and one for every length of duct
    const pieces = Math.max(1, Math.ceil(free / 1.25))
    for (let k = i === 0 ? 1 : 0; k <= pieces; k++) {
      if (k === pieces && i === route.length - 2) continue
      const at = add(from, towards, first + (free * k) / pieces)
      addRing(parts, 'galvanised', radius, 0.007, 0.035, at, towards)
    }
  })
}

export const ductBend = (radius: number): number => radius * DUCT_BEND

function addRing(
  parts: Parts,
  material: 'galvanised' | 'black' | 'steel' | 'red' | 'blue',
  radius: number,
  thickness: number,
  length: number,
  at: Point,
  towards: Point,
  sides = DUCT_SIDES,
): void {
  const turn: Point =
    Math.abs(towards[1]) > 0.5
      ? [0, 0, Math.PI / 2]
      : Math.abs(towards[2]) > 0.5
        ? [0, Math.PI / 2, 0]
        : [0, 0, 0]
  parts.add(material, clip(radius, thickness, length, sides), at, turn)
}

/** A pipe that has a route of its own on the stage, but may lie in the same place as others. */
export interface RoutedPipe {
  readonly id: string
  /** From where all of them begin. */
  readonly route: readonly Point[]
  readonly radius: number
}

/** A piece of pipe that one or more of them share. */
export interface SharedPipe {
  /** Those that are in it. The first one of them names it. */
  readonly ids: readonly string[]
  readonly route: readonly Point[]
  /** It has as much room as all of them together. */
  readonly radius: number
  /** Where it begins and ends on the way of each of them, as shares of that, in the order of `ids`. */
  readonly shares: readonly (readonly [from: number, to: number])[]
}

/** Whether two directions are so close to each other that two pipes lie in each other. */
const isSameWay = (a: Point, b: Point): boolean =>
  a.every((to, axis) => Math.abs(to - (b[axis] ?? 0)) < 1e-3)

/**
 * Makes one thick pipe of the pipes that begin in the same place, as far as they go the same way, and
 * lets them branch off where they part. The building file has a route for each of them, all the way from
 * the plant to its cabinet.
 */
export function shareOf(pipes: readonly RoutedPipe[]): SharedPipe[] {
  const shared: SharedPipe[] = []
  interface Going extends RoutedPipe {
    /** What is left of its route. It begins where it is now. */
    readonly left: readonly Point[]
    readonly length: number
    readonly done: number
  }
  const follow = (all: readonly Going[]): void => {
    const [first] = all
    const start = first?.left[0]
    if (!first || !start) return
    const begun = all.map(({ done, length }) => done / length)
    const route: Point[] = [start]
    let going = all
    for (;;) {
      const nexts = going.map(({ left: [at, next] }) => (at && next ? direction(at, next) : null))
      const [lead] = nexts
      const steps = nexts.flatMap((it) => (it ? [it[1]] : []))
      const isTogether =
        lead != null && nexts.every((it) => it !== null && isSameWay(it[0], lead[0]))
      if (!isTogether) break
      const step = Math.min(...steps)
      const at = add(route.at(-1) ?? start, lead[0], step)
      route.push(at)
      going = going.map((it) => {
        const [, next = at, ...others] = it.left
        const isThere = direction(at, next)[1] < SAME
        return {
          ...it,
          done: it.done + step,
          left: isThere ? [at, ...others] : [at, next, ...others],
        }
      })
    }
    if (route.length > 1) {
      shared.push({
        ids: all.map(({ id }) => id),
        route: tidyRoute(route),
        radius: Math.hypot(...all.map(({ radius }) => radius)),
        shares: going.map(({ done, length }, i) => [begun[i] ?? 0, Math.min(1, done / length)]),
      })
    }
    // By the same measure as above: pipes that are followed together must get further, or this never ends.
    const ways: { towards: Point; pipes: Going[] }[] = []
    for (const it of going) {
      const [at, next] = it.left
      if (!at || !next) continue
      const [towards] = direction(at, next)
      const way = ways.find((other) => isSameWay(towards, other.towards))
      if (way) way.pipes.push(it)
      else ways.push({ towards, pipes: [it] })
    }
    for (const way of ways) follow(way.pipes)
  }
  const starts = new Map<string, Going[]>()
  for (const pipe of pipes) {
    const key = (pipe.route[0] ?? []).map((it) => it.toFixed(2)).join()
    const going = { ...pipe, left: pipe.route, length: lengthOf(pipe.route), done: 0 }
    starts.set(key, [...(starts.get(key) ?? []), going])
  }
  for (const all of starts.values()) follow(all)
  return shared
}

import { isSeated, type Pose } from './figure'
import { type Floor, lengthOfPath, type Spot2 } from './floor'

/** Somewhere to be, and how. `turn` is in radians, and zero looks along z. */
export interface Place {
  readonly at: Spot2
  readonly turn: number
  readonly pose: Pose
}

/** A place on a round, and how many seconds to stay there. */
export interface Stop extends Place {
  readonly seconds: number
}

/** How someone goes: with free arms, or with both hands on a trolley. */
export type Manner = 'walking' | 'pushing'

/** Someone on a round at one moment. */
export interface Walker {
  readonly at: Spot2
  readonly turn: number
  /** How far one leg is in front of the other, from -1 to 1. It is 0 for who stands. */
  readonly stride: number
  readonly manner: Manner
}

/** In m/s. A little slower than outdoors. */
const SPEED = 1.15
/** The metres for a step with each leg. */
const TWO_STEPS = 1.35
/** The seconds to get up, or to sit down. */
export const RISE = 0.8
/** The first and the last step are smaller, and turn to where the person looks. */
const FIRST_STEP = 0.35
/**
 * Where someone can stand up from a chair and from a sofa: so many metres ahead of it and to its side,
 * the best place first. A chair stands at a table, and a sofa has a side.
 */
const FROM_CHAIR = [0, -0.2, -0.4].flatMap((ahead) => [
  [ahead, 0.62],
  [ahead, -0.62],
])
const FROM_SOFA = [0.78, 0.92].flatMap((ahead) => [
  [ahead, 0],
  [ahead, 0.25],
  [ahead, -0.25],
])

/** A part of a round. `at` gives the person when so much of it is done, from 0 to 1. */
interface Section {
  readonly seconds: number
  readonly at: (share: number) => Walker
}

/** Where someone stands who has just got up from this place. `null` when there is no room for it. */
export function besideSeat(floor: Floor, { at: [x, z], turn, pose }: Place): Spot2 | null {
  if (!isSeated(pose)) return [x, z]
  const [sin, cos] = [Math.sin(turn), Math.cos(turn)]
  const spots = (pose === 'sofa' ? FROM_SOFA : FROM_CHAIR).map(([ahead = 0, aside = 0]): Spot2 => [
    x + sin * ahead + cos * aside,
    z + cos * ahead - sin * aside,
  ])
  return spots.find((it) => floor.isFree(it)) ?? null
}

/**
 * A walk from place to place, always around what stands on the floor. Where someone is on it follows
 * only from the time, so a film looks the same each time. An office worker goes to a shelf and back,
 * and a customer from the entrance past some shelves to the checkout.
 */
export class Round {
  readonly seconds: number

  private constructor(
    /** Each way on foot. */
    readonly paths: readonly (readonly Spot2[])[],
    private readonly sections: readonly Section[],
  ) {
    this.seconds = sections.reduce((sum, it) => sum + it.seconds, 0)
  }

  /** `null` when the first stop cannot be left, or another one not be reached. */
  static through(floor: Floor, stops: readonly Stop[], manner: Manner = 'walking'): Round | null {
    const [home] = stops
    if (!home) return null
    // Whoever stands there is the one who walks.
    const own = isSeated(home.pose) ? undefined : home.at
    const feet = stops.map((it) => besideSeat(floor, it))
    const paths: Spot2[][] = []
    const sections: Section[] = []
    for (const [i, stop] of stops.entries()) {
      const foot = feet[i]
      if (!foot) return null
      const stand = (at: Spot2): Walker => ({ at, turn: stop.turn, stride: 0, manner })
      const last = paths.at(-1)
      if (last && isSeated(stop.pose)) {
        sections.push({ seconds: RISE, at: (t) => stand(along([foot, stop.at], smooth(t))) })
      }
      sections.push({ seconds: stop.seconds, at: () => stand(stop.at) })
      const [next, nextFoot] = [stops[i + 1], feet[i + 1]]
      if (!next) break
      if (isSeated(stop.pose)) {
        sections.push({ seconds: RISE, at: (t) => stand(along([stop.at, foot], smooth(t))) })
      }
      const path = nextFoot && floor.route(foot, nextFoot, own)
      if (!path) return null
      paths.push(path)
      sections.push(walk(path, stop.turn, next.turn, manner))
    }
    return new Round(paths, sections)
  }

  /** The person so many seconds after the start. Before it and after the end, they stand still. */
  at(seconds: number): Walker {
    let left = Math.max(0, seconds)
    for (const it of this.sections) {
      if (left < it.seconds) return it.at(left / it.seconds)
      left -= it.seconds
    }
    const last = this.sections.at(-1)
    if (!last) throw new Error('A round has at least one stop')
    return last.at(1)
  }
}

const smooth = (t: number) => t * t * (3 - 2 * t)

function walk(path: readonly Spot2[], from: number, to: number, manner: Manner): Section {
  const length = lengthOfPath(path)
  return {
    seconds: length / SPEED,
    at: (share) => {
      const done = share * length
      const [a, b] = [Math.max(0, done - 0.18), Math.min(length, done + 0.18)]
      const [behind, ahead] = [along(path, a / (length || 1)), along(path, b / (length || 1))]
      const heading = Math.atan2(ahead[0] - behind[0], ahead[1] - behind[1])
      const [started, ending] = [done / FIRST_STEP, (length - done) / FIRST_STEP]
      const turn =
        started < Math.min(1, ending)
          ? towards(from, heading, smooth(started))
          : ending < 1
            ? towards(to, heading, smooth(ending))
            : heading
      const step = Math.sin((done / TWO_STEPS) * 2 * Math.PI) * Math.min(1, started, ending)
      return { at: along(path, share), turn, stride: step, manner }
    },
  }
}

/** The shorter way round from one direction to another. */
function towards(from: number, to: number, share: number): number {
  const apart = Math.atan2(Math.sin(to - from), Math.cos(to - from))
  return from + apart * share
}

/** The point after so much of the path, from 0 to 1. */
function along(path: readonly Spot2[], share: number): Spot2 {
  let left = share * lengthOfPath(path)
  for (const [i, point] of path.entries()) {
    const next = path[i + 1]
    if (!next) return point
    const length = Math.hypot(next[0] - point[0], next[1] - point[1])
    if (left <= length && length > 0) {
      const part = left / length
      return [point[0] + (next[0] - point[0]) * part, point[1] + (next[1] - point[1]) * part]
    }
    left -= length
  }
  return [0, 0]
}

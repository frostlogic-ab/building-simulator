/** A point or a direction in the room, in metres: x to the right, y up, z towards the viewer. */
export type Point = readonly [x: number, y: number, z: number]

export const distance = (a: Point, b: Point): number =>
  Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2])

export const lerp = (a: Point, b: Point, t: number): Point => [
  a[0] + (b[0] - a[0]) * t,
  a[1] + (b[1] - a[1]) * t,
  a[2] + (b[2] - a[2]) * t,
]

const SEGMENTS_PER_CORNER = 8

/** Replaces every corner by a curve that starts at most `radius` metres before the corner. */
export function roundCorners(points: readonly Point[], radius: number): Point[] {
  const rounded: Point[] = []
  points.forEach((corner, i) => {
    const before = points[i - 1]
    const after = points[i + 1]
    if (!before || !after) {
      rounded.push(corner)
      return
    }
    // Two corners that share a short piece get at most half of it each.
    const reach = Math.min(radius, distance(before, corner) / 2, distance(corner, after) / 2)
    const start = lerp(corner, before, reach / distance(before, corner))
    const end = lerp(corner, after, reach / distance(corner, after))
    for (let k = 0; k <= SEGMENTS_PER_CORNER; k++) {
      const t = k / SEGMENTS_PER_CORNER
      rounded.push(lerp(lerp(start, corner, t), lerp(corner, end, t), t))
    }
  })
  return rounded.filter((point, i) => {
    const previous = rounded[i - 1]
    return !previous || distance(previous, point) > 1e-4
  })
}

export function lengthOf(points: readonly Point[]): number {
  let length = 0
  points.forEach((point, i) => {
    const previous = points[i - 1]
    if (previous) length += distance(previous, point)
  })
  return length
}

/** The part of the line between `from` and `to` metres from its start. */
export function slice(points: readonly Point[], from: number, to: number): Point[] {
  const part: Point[] = []
  let walked = 0
  points.forEach((point, i) => {
    const previous = points[i - 1]
    if (!previous) {
      if (from <= 0) part.push(point)
      return
    }
    const step = distance(previous, point)
    const at = (metres: number) => lerp(previous, point, (metres - walked) / step)
    if (from > walked && from < walked + step) part.push(at(from))
    if (to > walked && to < walked + step) part.push(at(to))
    else if (walked + step >= from && walked + step <= to) part.push(point)
    walked += step
  })
  return part
}

/** `count` points at equal distances along the line, both ends included. */
export function resample(points: readonly Point[], count: number): Point[] {
  const [first] = points
  if (!first) throw new Error('A line needs at least one point')
  const spacing = lengthOf(points) / (count - 1)
  const samples: Point[] = [first]
  let walked = 0
  points.forEach((point, i) => {
    const previous = points[i - 1]
    if (!previous) return
    const step = distance(previous, point)
    while (samples.length < count - 1 && samples.length * spacing <= walked + step) {
      samples.push(lerp(previous, point, (samples.length * spacing - walked) / step))
    }
    walked += step
  })
  samples.push(points[points.length - 1] ?? first)
  return samples
}

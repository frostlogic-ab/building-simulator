import { box, cylinder, Parts, roundedBox } from '../../scene/geometry'
import { keepApart } from '../../scene/paint'
import { type MakePart, stillPart } from './part'
import { ALONG_Z } from './shapes'

/** Of a casing that is 0.8 m deep. All of it grows with the depth. */
const [USUAL_WIDTH, BASE, WALL, FLOOR] = [0.8, 0.12, 0.04, 0.03]

/** A door is at most so wide, for its height. */
const WIDEST = 1.9

/** The name of the group with the doors, which fade by themselves when the unit is opened. */
export const DOORS = 'doors'

/** The measures of the inside of a casing, for the space that it fills. Heights are from below. */
export function insideOf({ height, width }: { height: number; width: number }) {
  const scale = width / USUAL_WIDTH
  const [base, wall, floor] = [BASE * scale, WALL * scale, FLOOR * scale]
  const deck = (height - base - 2 * wall - floor) / 2
  return {
    base,
    wall,
    floor,
    /** The height of each of the two decks. */
    deck,
    width: width - 2 * wall,
    lower: base + wall + deck / 2,
    upper: base + wall + deck + floor + deck / 2,
  }
}

/**
 * The house of a unit: two decks with insulated walls on a frame, and see-through doors along the
 * front, so that everybody can look at what is inside.
 */
export const makeCasing: MakePart = ({ room, doors }, materials) => {
  const { length, height, width } = room
  const inside = insideOf(room)
  const { base, wall, floor } = inside
  const s = width / USUAL_WIDTH
  const low = -height / 2
  const front = width / 2
  const parts = new Parts()

  // The frame it stands on, with feet to level it
  const rail = base * 0.5
  const railAt = low + base - rail / 2
  for (const side of [-1, 1]) {
    parts.add('frame', box(length, rail, 0.05 * s), [0, railAt, side * (front - 0.04 * s)])
    parts.add('frame', box(0.05 * s, rail, width - 0.03 * s), [
      side * (length / 2 - 0.025 * s),
      railAt,
      0,
    ])
  }
  const feet = Math.max(2, Math.round(length / (1.4 * s)) + 1)
  for (let i = 0; i < feet; i++) {
    const x = (i / (feet - 1) - 0.5) * (length - 0.16 * s)
    for (const side of [-1, 1]) {
      const z = side * (front - 0.05 * s)
      parts.add('steel', cylinder(0.012 * s, base * 0.5, 12), [x, low + base * 0.3, z])
      parts.add('black', cylinder(0.034 * s, base * 0.16, 24), [x, low + base * 0.08, z])
    }
  }

  // Bottom, top, back and ends
  const [bottom, top] = [low + base, height / 2]
  const high = top - bottom
  const middle = (bottom + top) / 2
  parts.add('casing', box(length, wall, width), [0, bottom + wall / 2, 0])
  parts.add('casing', roundedBox(length + 0.012, wall, width + 0.012, 0.008), [
    0,
    top - wall / 2,
    0,
  ])
  parts.add('casing', box(length, high - 0.004, wall), [0, middle, -front + wall / 2])
  for (const side of [-1, 1]) {
    const x = side * (length / 2 - wall / 2)
    parts.add('casing', box(wall, high - 0.004, width - 0.004), [x, middle, 0])
  }
  const between = low + inside.lower + inside.deck / 2 + floor / 2
  parts.add('casing', box(length - 2 * wall, floor, width - wall - 0.01), [
    0,
    between,
    wall / 2 - 0.005,
  ])

  // Inside, the insulation is behind sheet metal: painted at the back, and bare on the floor.
  const lining = 0.0015
  for (const deck of [inside.lower, inside.upper]) {
    const [y, tall, wide] = [low + deck, inside.deck, length - 2 * wall]
    parts.add('white', box(wide, tall, lining), [0, y, -inside.width / 2 + lining / 2])
    parts.add('galvanised', box(wide, lining, inside.width), [0, y - tall / 2 + lining / 2, 0])
  }

  // The profiles that hold the doors
  const edges = [-length / 2, ...splitDoors(doors, inside.deck * WIDEST, length), length / 2]
  const bar = 0.034 * s
  const face = front - bar / 2 + 0.003
  for (const x of edges) {
    const at = Math.max(-length / 2 + bar / 2, Math.min(length / 2 - bar / 2, x))
    parts.add('frame', roundedBox(bar, high, bar, 0.006), [at, middle, face])
    // The joint between two panels goes on over the top.
    if (Math.abs(x) < length / 2 - 0.01) {
      parts.add('dark', box(0.004, 0.002, width - 0.02), [x, top + 0.0002, 0])
    }
  }
  const bars = [bottom + bar / 2, between, top - bar / 2]
  for (const y of bars) {
    parts.add('frame', roundedBox(length, bar, bar, 0.006), [0, y, face - 0.001])
  }

  const doorParts = new Parts()
  edges.slice(1).forEach((end, i) => {
    const start = edges[i] ?? end
    const [wide, x] = [end - start - bar - 0.006, (start + end) / 2]
    if (wide < 0.03) return
    for (const [from, to] of [bars.slice(0, 2), bars.slice(1)]) {
      if (from === undefined || to === undefined) continue
      const [tall, y] = [to - from - bar - 0.006, (from + to) / 2]
      addDoor(doorParts, [x, y, front - 0.012], wide, tall, s)
    }
  })
  const group = parts.build(materials)
  const doorGroup = doorParts.build(materials)
  doorGroup.name = DOORS
  keepApart(doorGroup)
  group.add(doorGroup)
  return stillPart(group, room)
}

/** Adds a pane with a thin frame, two hinges and a handle. */
function addDoor(
  parts: Parts,
  [x, y, z]: readonly [number, number, number],
  wide: number,
  tall: number,
  s: number,
): void {
  const edge = 0.012 * s
  for (const side of [-1, 1]) {
    parts.add('aluminium', box(wide, edge, 0.018), [x, y + side * (tall / 2 - edge / 2), z])
    parts.add('aluminium', box(edge, tall, 0.018), [x + side * (wide / 2 - edge / 2), y, z])
    const hinge = [x - wide / 2 + 0.002, y + side * tall * 0.33, z + 0.014] as const
    parts.add('black', cylinder(0.0065 * s, 0.045 * s, 12), hinge)
  }
  parts.add('acrylic', box(wide - 2 * edge, tall - 2 * edge, 0.005), [x, y, z])
  if (wide < 0.12) return
  const handle = x + wide / 2 - edge - 0.012 * s
  parts.add('black', roundedBox(0.017 * s, 0.095 * s, 0.012, 0.005), [handle, y, z + 0.026])
  for (const side of [-1, 1]) {
    parts.add(
      'black',
      cylinder(0.006 * s, 0.024, 10),
      [handle, y + side * 0.034 * s, z + 0.014],
      ALONG_Z,
    )
  }
}

/** Puts more doors where one would be too wide. */
function splitDoors(doors: readonly number[], widest: number, length: number): number[] {
  const edges = [-length / 2, ...doors, length / 2]
  return edges.slice(1).flatMap((end, i) => {
    const start = edges[i] ?? end
    const pieces = Math.max(1, Math.ceil((end - start) / widest - 0.01))
    const inner = Array.from(
      { length: pieces },
      (_, k) => start + ((k + 1) * (end - start)) / pieces,
    )
    return i === edges.length - 2 ? inner.slice(0, -1) : inner
  })
}

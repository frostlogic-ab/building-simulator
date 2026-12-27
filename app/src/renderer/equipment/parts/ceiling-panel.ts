import { box, cylinder, Parts, pipe, type Point, roundedBox } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'
import { count } from './shapes'

/** The thickness of the plate, and of the insulation on it, in metres. */
const [PLATE, COVER] = [0.045, 0.028]
/** How much smaller the insulation is than the plate, all around. */
const IN_FROM_EDGE = 0.05
/** The outside of a pipe on it, and how many there are across. */
const [PIPE, PIPES] = [0.011, 4]
/** No room is too low for the plate and its pipes. */
export const LOWEST = 0.13
/** From each end to what it hangs from, and the furthest from one of those to the next. */
const [FROM_END, BETWEEN] = [0.4, 2]

/** Where the water is above the underside of the plate, in metres. */
export const PIPES_UP = 0.1
/** From each end of the plate to the pipe there that joins the others. */
export const HEADER = 0.06

/** Where the pipes are across a plate of this width, from its middle. */
export const pipesAcross = (width: number): number[] =>
  count(PIPES).map((i) => ((i + 0.5) / PIPES - 0.5) * width)

/** A white plate that hangs from the ceiling, with the pipes that warm it on top. */
export const makeCeilingPanel: MakePart = ({ sizes, room }, materials) => {
  const length = Math.min(sizes['length'] ?? room.length, room.length)
  const height = Math.max(LOWEST, room.height)
  const { width } = room
  const under = -height / 2
  const parts = new Parts()
  parts.add('white', roundedBox(length, PLATE, width, 0.012), [0, under + PLATE / 2, 0])
  const cover = box(length - 2 * IN_FROM_EDGE, COVER, Math.max(0.01, width - 2 * IN_FROM_EDGE))
  parts.add('foam', cover, [0, under + PLATE + COVER / 2, 0])

  const across = pipesAcross(width)
  const [first = 0, last = 0] = [across[0], across.at(-1)]
  // Cut open to show the water. They need no insulation of their own on a plate that is covered.
  const lay = (from: Point, to: Point) => {
    parts.add('cutCopper', pipe([from, to], PIPE, 0, 16))
  }
  const [end, up] = [length / 2 - HEADER, under + PIPES_UP]
  for (const z of across) lay([-end, up, z], [end, up, z])
  for (const x of [-end, end]) lay([x, up, first - PIPE], [x, up, last + PIPE])

  // Rods to the ceiling, with a bar across that the pipes lie on
  const span = Math.max(0, length - 2 * FROM_END)
  const pieces = Math.max(1, Math.ceil(span / BETWEEN))
  const top = under + PLATE + COVER
  for (const i of count(pieces + 1)) {
    const x = (i / pieces - 0.5) * span
    const bar = PIPES_UP - PIPE - PLATE - COVER
    parts.add('black', box(0.025, bar, last - first + 0.06), [x, top + bar / 2, 0])
    for (const side of [-1, 1]) {
      const at = [x, (top + height / 2) / 2, (side * width) / 4] as const
      parts.add('black', cylinder(0.004, height / 2 - top, 8), at)
    }
  }
  return stillPart(parts.build(materials), { length, height, width })
}

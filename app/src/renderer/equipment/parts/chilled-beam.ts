import { box, cylinder, Parts, pipe, type Point, roundedBox } from '../../scene/geometry'
import { HEADER, LOWEST, PIPES_UP, pipesAcross } from './ceiling-panel'
import { type MakePart, stillPart } from './part'
import { ALONG_X, count } from './shapes'

const PIPE = 0.011
/** The slots that the cold air falls through, and how wide each one is, in metres. */
const [SLOTS, SLOT] = [3, 0.03]
/** The furthest from one of the rods that it hangs from to the next. */
const BETWEEN = 2.5

/**
 * A long white box under the ceiling. Warm air of the room rises into it, and cold air falls through
 * the slots in its underside. The pipes with the cold water lie on top, where they are cut open.
 */
export const makeChilledBeam: MakePart = ({ sizes, room }, materials) => {
  const length = Math.min(sizes['length'] ?? room.length, room.length)
  const height = Math.max(LOWEST, room.height)
  const { width } = room
  const [under, shell] = [-height / 2, PIPES_UP - PIPE - 0.012]
  const parts = new Parts()
  parts.add('white', roundedBox(length, shell, width, 0.016), [0, under + shell / 2, 0])
  for (const i of count(SLOTS)) {
    const z = ((i + 0.5) / SLOTS - 0.5) * width * 0.86
    parts.add('dark', box(length - 0.16, 0.004, SLOT), [0, under - 0.001, z])
    parts.add('white', box(length - 0.16, 0.005, 0.005), [0, under - 0.002, z])
  }
  for (const end of [-1, 1]) {
    parts.add('casing', box(0.012, shell * 0.96, width * 0.98), [
      end * (length / 2),
      under + shell / 2,
      0,
    ])
  }

  const across = pipesAcross(width)
  const [first = 0, last = 0] = [across[0], across.at(-1)]
  const lay = (from: Point, to: Point) => {
    parts.add('cutCopper', pipe([from, to], PIPE, 0, 16))
  }
  const [end, up] = [length / 2 - HEADER, under + PIPES_UP]
  for (const z of across) lay([-end, up, z], [end, up, z])
  for (const x of [-end, end]) lay([x, up, first - PIPE], [x, up, last + PIPE])
  // Thin fins on the pipes
  const fins = Math.max(2, Math.floor((length - 0.4) / 0.25))
  for (const i of count(fins)) {
    const x = ((i + 0.5) / fins - 0.5) * (length - 0.3)
    parts.add('aluminium', box(0.002, 0.034, width * 0.9), [x, up, 0])
  }

  // Where the supply air comes in, and the rods to the ceiling
  parts.add(
    'galvanised',
    cylinder(shell * 0.42, 0.03, 28),
    [-length / 2 - 0.01, under + shell / 2, 0],
    ALONG_X,
  )
  const span = Math.max(0, length - 0.8)
  const pieces = Math.max(1, Math.ceil(span / BETWEEN))
  const rod = height - shell
  for (const i of count(pieces + 1)) {
    for (const side of [-1, 1]) {
      const at = [(i / pieces - 0.5) * span, height / 2 - rod / 2, side * width * 0.47] as const
      parts.add('black', cylinder(0.004, rod, 8), at)
    }
  }
  return stillPart(parts.build(materials), { length, height, width })
}

import { box, cylinder, Parts, roundedBox } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'

/** The posts and the rails, and the floor plate, in metres. */
const [POST, PLATE, FEET] = [0.03, 0.025, 0.035]

/** A floor plate on feet, with an open rack along its back that carries what stands in front of it. */
export const makeFrame: MakePart = ({ room }, materials) => {
  const { length, height, width } = room
  const parts = new Parts()
  const floor = -height / 2
  const back = -width / 2 + POST / 2
  parts.add('frame', roundedBox(length, PLATE, width, 0.004), [0, floor + FEET + PLATE / 2, 0])
  for (const x of [-1, 1]) {
    for (const z of [-1, 1]) {
      const at = [x * (length / 2 - 0.05), floor + FEET / 2, z * (width / 2 - 0.05)] as const
      parts.add('black', cylinder(0.022, FEET, 16), at)
    }
  }
  const from = floor + FEET + PLATE
  const upright = height / 2 - from
  for (const x of [-1, 0, 1]) {
    const at = [(x * (length - POST)) / 2, from + upright / 2, back] as const
    parts.add('frame', box(POST, upright, POST), at)
  }
  for (const share of [0.28, 0.66, 1]) {
    const y = from + upright * share - POST / 2
    parts.add('frame', box(length, POST, POST * 0.8), [0, y, back])
  }
  return stillPart(parts.build(materials), room)
}

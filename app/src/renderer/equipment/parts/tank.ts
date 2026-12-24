import { cylinder, Parts, sphere, torus } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'
import { ALONG_Z, count, QUARTER } from './shapes'

/** How much of the height the feet are, and each of the rounded ends. */
const [FEET, END] = [0.07, 0.1]

/** A round tank on three feet, as large as there is room for. It has a thermometer in front. */
export const makeTank: MakePart = ({ room }, materials) => {
  const { height } = room
  const radius = Math.min(room.length, room.width) / 2
  const [bottom, top] = [-height / 2 + height * FEET, height / 2]
  const end = Math.min(height * END, radius * 0.6)
  const straight = top - bottom - 2 * end
  const middle = (top + bottom) / 2

  const parts = new Parts()
  // A little smaller than the room, for the bands around it.
  const r = radius * 0.985
  parts.add('white', cylinder(r, straight, 56), [0, middle, 0])
  for (const [side, y] of [
    [1, top - end],
    [-1, bottom + end],
  ] as const) {
    const cap = sphere(r, 56).scale(1, end / r, 1)
    parts.add('white', cap, [0, y, 0])
    parts.add('galvanised', torus(r, radius * 0.015), [0, y - side * end * 0.1, 0], [QUARTER, 0, 0])
  }
  for (const i of count(3)) {
    const angle = (i / 3) * Math.PI * 2 + 0.5
    const foot = cylinder(radius * 0.07, height * FEET + end, 16)
    const at = [Math.cos(angle) * radius * 0.7, (-height / 2 + bottom + end) / 2, 0] as const
    parts.add('dark', foot, [at[0], at[1], Math.sin(angle) * radius * 0.7])
  }
  // The thermometer, in the upper half where the water is taken out
  const dial = Math.min(radius * 0.18, 0.05)
  const face = [0, middle + straight * 0.25, r] as const
  parts.add('steel', cylinder(dial, dial * 0.5, 32), face, ALONG_Z)
  parts.add('white', cylinder(dial * 0.86, dial * 0.52, 32), face, ALONG_Z)
  parts.add('red', cylinder(dial * 0.12, dial * 0.56, 12), face, ALONG_Z)
  return stillPart(parts.build(materials), { length: 2 * radius, height, width: 2 * radius })
}

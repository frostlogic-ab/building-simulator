import { box, cylinder, Parts, roundedBox } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'
import { ALONG_Z, count } from './shapes'

/** How thick it is, in metres. */
const DEPTH = 0.02

/** A flat box on a wall, with a screen, two buttons, and slots that let the air of the room in. */
export const makeWallUnit: MakePart = ({ room }, materials) => {
  const [w, h, d] = [room.length, room.height, Math.min(DEPTH, room.width)]
  const parts = new Parts()
  parts.add('dark', box(w * 0.94, h * 0.96, 0.004), [0, 0, -d / 2 + 0.002])
  parts.add('white', roundedBox(w, h, d - 0.004, Math.min(0.006, d / 3)), [0, 0, 0])
  const front = d / 2 - 0.002
  parts.add('black', roundedBox(w * 0.76, h * 0.38, 0.003, 0.0012), [0, h * 0.2, front])
  parts.add('screen', box(w * 0.66, h * 0.3, 0.001), [0, h * 0.2, front + 0.0016])
  // The temperature in large digits, and the setpoint under it
  parts.add('dark', box(w * 0.3, h * 0.09, 0.0004), [-w * 0.08, h * 0.23, front + 0.0022])
  parts.add('dark', box(w * 0.42, h * 0.02, 0.0004), [0, h * 0.11, front + 0.0022])
  for (const x of [-0.2, 0.2]) {
    parts.add('casing', cylinder(w * 0.1, 0.002, 28), [x * w, -h * 0.13, front + 0.0006], ALONG_Z)
    parts.add('dark', box(w * 0.08, h * 0.008, 0.0006), [x * w, -h * 0.13, front + 0.0018])
  }
  parts.add('dark', box(w * 0.008, w * 0.08, 0.0006), [w * 0.2, -h * 0.13, front + 0.0018])
  for (const i of count(4)) {
    const slot = box(w * 0.5, h * 0.014, 0.0006)
    parts.add('dark', slot, [0, -h * (0.3 + i * 0.04), front + 0.0003])
  }
  return stillPart(parts.build(materials), { length: w, height: h, width: d })
}

import { box, Parts, roundedBox } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'
import { count } from './shapes'

/** The usual width of one rack, and the gap to the next, in metres. */
const [WIDTH, GAP] = [0.68, 0.04]
/** The height of one server, with the gap to the one above it. */
const UNIT = 0.102
/** How far the frame reaches above and below the servers. */
const RIM = 0.13

/** Racks side by side, as many as fit, full of servers with their small lamps in front. */
export const makeServerRack: MakePart = ({ room }, materials) => {
  const { length, height, width } = room
  const racks = Math.max(1, Math.round(length / WIDTH))
  const each = length / racks
  const servers = Math.max(1, Math.floor((height - 2 * RIM) / UNIT))
  const front = width / 2
  const parts = new Parts()
  for (const rack of count(racks)) {
    const x = (rack + 0.5) * each - length / 2
    const inside = each - GAP - 0.08
    parts.add('black', roundedBox(each - GAP, height, width - 0.05, 0.015), [x, 0, -0.025])
    for (const i of count(servers)) {
      const y = RIM + (i + 0.5) * UNIT - height / 2
      const material = i % 5 === 3 ? 'steel' : 'dark'
      parts.add(material, box(inside, UNIT * 0.74, 0.02), [x, y, front - 0.04])
      // Two or three lamps on each
      for (const lamp of count(i % 3 === 0 ? 2 : 3)) {
        const at = [x - inside / 2 + 0.05 + lamp * 0.045, y, front - 0.028] as const
        parts.add(lamp === 1 ? 'blue' : 'screen', box(0.016, 0.011, 0.004), at)
      }
    }
  }
  return stillPart(parts.build(materials), room)
}

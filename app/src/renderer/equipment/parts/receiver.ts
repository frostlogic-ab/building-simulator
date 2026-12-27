import { box, cylinder, Parts, sphere, torus } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'
import { ALONG_X, ALONG_Z } from './shapes'

/** How long it is, for its radius. */
const SLENDER = 6.4
/** From the shell to the end of a pipe on it, in metres. */
const STUB = 0.03

/**
 * A steel tank that lies, where liquid refrigerant waits. What has condensed enters on the right, and
 * the liquid leaves on the left from below. A small window in front shows how high it stands.
 */
export const makeReceiver: MakePart = ({ sizes, room }, materials) => {
  // The volume of a cylinder with this shape, in litres
  const volume = (sizes['volume'] ?? 10) / 1000
  const wanted = (volume / (Math.PI * SLENDER)) ** (1 / 3)
  const r = Math.min(wanted, room.length / SLENDER, room.height / 2.1, room.width / 2.1)
  const straight = r * SLENDER - 2 * r
  const parts = new Parts()
  parts.add('steel', cylinder(r, straight, 40), undefined, ALONG_X)
  for (const side of [-1, 1]) {
    parts.add('steel', sphere(r, 32), [(side * straight) / 2, 0, 0])
    const band = [side * straight * 0.32, 0, 0] as const
    parts.add('frame', torus(r * 1.02, r * 0.06), band, [0, Math.PI / 2, 0])
    parts.add('frame', box(r * 0.3, r * 0.7, r * 1.5), [band[0], -r * 1.05, 0])
  }
  // The glass where one sees the liquid
  parts.add('brass', cylinder(r * 0.3, r * 0.24, 24), [0, 0, r], ALONG_Z)
  parts.add('dark', cylinder(r * 0.2, r * 0.27, 24), [0, 0, r], ALONG_Z)

  const end = straight / 2 + r
  for (const side of [-1, 1]) {
    parts.add('brass', cylinder(r * 0.24, 2 * STUB, 6), [side * end, 0, 0], ALONG_X)
  }
  return {
    ...stillPart(parts.build(materials), { length: 2 * end, height: 2 * r, width: 2 * r }),
    ports: { inlet: [end + STUB, 0, 0], outlet: [-end - STUB, 0, 0] },
  }
}

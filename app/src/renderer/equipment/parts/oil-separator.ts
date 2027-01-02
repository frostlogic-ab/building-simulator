import { CapsuleGeometry } from 'three/webgpu'
import { box, cylinder, Parts, torus } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'
import { ALONG_X, ALONG_Z, count, QUARTER } from './shapes'

/**
 * A steel bottle that stands. The hot gas turns round in it, and the oil that it took along from the
 * compressors runs down to the bottom. The gas enters behind it, and leaves on its right.
 */
export const makeOilSeparator: MakePart = ({ room }, materials) => {
  const r = Math.min(room.length, room.width) * 0.42
  const leg = r * 0.5
  const straight = room.height - leg - 2 * r
  const middle = leg / 2
  const parts = new Parts()
  parts.add('steel', new CapsuleGeometry(r, straight, 8, 28), [0, middle, 0])
  for (const y of [-0.5, 0.5]) {
    parts.add('steel', torus(r, r * 0.03), [0, middle + y * straight, 0], [QUARTER, 0, 0])
  }
  for (const i of count(3)) {
    const angle = (i / 3) * 2 * Math.PI + 0.5
    const long = leg + r * 0.6
    const at = [
      Math.cos(angle) * r * 0.75,
      (long - room.height) / 2,
      Math.sin(angle) * r * 0.75,
    ] as const
    parts.add('frame', box(r * 0.16, long, r * 0.16), at)
  }
  // The glass where one sees the oil, and the valve that lets it out
  const low = middle - straight * 0.3
  parts.add('brass', cylinder(r * 0.26, r * 0.2, 24), [0, low, r], ALONG_Z)
  parts.add('ochre', cylinder(r * 0.18, r * 0.23, 24), [0, low, r], ALONG_Z)
  parts.add('brass', cylinder(r * 0.12, r * 0.5, 12), [0, middle - straight / 2 - r, 0])

  const high = middle + straight * 0.25
  const inlet = [0, high, -r - 0.03] as const
  const outlet = [r + 0.03, high, 0] as const
  parts.add('brass', cylinder(r * 0.28, 0.06, 6), [0, high, -r], ALONG_Z)
  parts.add('brass', cylinder(r * 0.28, 0.06, 6), [r, high, 0], ALONG_X)
  const extent = { length: 2 * r, height: room.height, width: 2 * r }
  return { ...stillPart(parts.build(materials), extent), ports: { inlet, outlet } }
}

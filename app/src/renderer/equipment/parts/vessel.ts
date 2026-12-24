import { CapsuleGeometry } from 'three/webgpu'
import { box, cylinder, Parts, torus } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'
import { count, QUARTER } from './shapes'

/** How much longer the straight piece is than the radius. */
const STRAIGHT = 1.3
/** The part of the height under the vessel, for the pipe that joins it. */
const LEG = 0.55

/** A red vessel on three legs. A rubber skin in it keeps air apart from the water. */
export const makeVessel: MakePart = ({ sizes }, materials) => {
  const volume = (sizes['volume'] ?? 35) / 1000
  // A ball of 4/3 π r³ in two halves, with a cylinder of π r² · 1.3 r between them
  const r = (volume / (Math.PI * (4 / 3 + STRAIGHT))) ** (1 / 3)
  const [straight, leg] = [r * STRAIGHT, r * LEG]
  const height = 2 * r + straight + leg
  const middle = height / 2 - r - straight / 2
  const parts = new Parts()
  parts.add('red', new CapsuleGeometry(r, straight, 12, 40), [0, middle, 0])
  // The seam where its halves are pressed together
  parts.add('red', torus(r, r * 0.022), [0, middle, 0], [QUARTER, 0, 0])
  for (const i of count(3)) {
    const angle = (i / 3) * Math.PI * 2 + 0.5
    const [x, z] = [Math.cos(angle) * r * 0.72, Math.sin(angle) * r * 0.72]
    const long = leg + r * 0.5
    parts.add('black', cylinder(r * 0.06, long, 10), [x, -height / 2 + long / 2, z])
    parts.add('black', cylinder(r * 0.12, r * 0.05, 16), [x, -height / 2 + r * 0.025, z])
  }
  const under = middle - straight / 2 - r
  parts.add('steel', cylinder(r * 0.13, r * 0.16, 6), [0, under - r * 0.04, 0])
  parts.add('white', box(r * 0.75, r * 0.5, 0.002), [0, middle + r * 0.1, r * 1.001])
  parts.add('dark', box(r * 0.55, r * 0.05, 0.002), [0, middle + r * 0.22, r * 1.003])
  return {
    ...stillPart(parts.build(materials), { length: 2.05 * r, height, width: 2.05 * r }),
    ports: { water: [0, under - r * 0.1, 0] },
  }
}

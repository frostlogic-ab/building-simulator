import { box, Parts } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'
import { count, QUARTER, slab } from './shapes'

/** The bags of the filter that equipment.json leaves room for. */
const USUAL_BAG = 0.28

/** A row of bags of fine fibres, which the air fills. */
export const makeFilter: MakePart = ({ room, flow }, materials) => {
  const bag = Math.min(0.6, USUAL_BAG * Math.sqrt(room.height / 0.46))
  const length = bag + 0.04
  const start = -length / 2
  const still = new Parts()

  // The frame that slides in from the front, with a gasket
  const [w, h] = [room.width - 0.012, room.height - 0.012]
  for (const side of [-1, 1]) {
    still.add('galvanised', box(0.026, 0.026, w), [
      flow * (start + 0.015),
      side * (h / 2 - 0.013),
      0,
    ])
    still.add('galvanised', box(0.026, h, 0.026), [
      flow * (start + 0.015),
      0,
      side * (w / 2 - 0.013),
    ])
    still.add('black', box(0.006, 0.02, w), [flow * (start + 0.03), side * (h / 2 - 0.01), 0])
  }

  const bags = Math.max(3, Math.round(w / 0.085))
  const pitch = (w - 0.052) / bags
  const [mouth, tip] = [pitch * 0.47, pitch * 0.2]
  // Full of air: straight at first, and round at the end.
  const upper: [number, number][] = [
    [0, mouth],
    [bag * 0.3, mouth * 0.98],
    [bag * 0.7, mouth * 0.8],
    [bag * 0.93, tip * 1.4],
    [bag, tip * 0.5],
  ]
  const lower = upper.map(([x, z]): [number, number] => [x, -z]).reverse()
  const outline = [...lower.reverse(), ...upper.reverse()]
  const shape = slab(outline, h - 0.06).rotateX(-QUARTER)
  const turn = flow === 1 ? 0 : Math.PI
  for (const i of count(bags)) {
    const z = -w / 2 + 0.026 + (i + 0.5) * pitch
    still.add('filter', shape, [flow * (start + 0.028), 0, z], [0, turn, 0])
    // The bar between two mouths
    still.add('galvanised', box(0.012, h - 0.05, 0.008), [flow * (start + 0.018), 0, z - pitch / 2])
    for (const seam of [-0.25, 0, 0.25]) {
      const thread = box(bag * 0.62, 0.0025, mouth * 1.99)
      still.add('white', thread, [flow * (start + 0.03 + bag * 0.31), seam * h, z])
    }
  }
  // The handle to pull it out
  still.add('black', box(0.018, 0.1, 0.012), [flow * (start + 0.015), 0, w / 2 + 0.004])

  const part = stillPart(still.build(materials), {
    length,
    height: room.height,
    width: room.width,
  })
  return { ...part, longerBy: bag - USUAL_BAG }
}

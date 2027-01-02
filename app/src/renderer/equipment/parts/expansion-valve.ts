import { box, cylinder, Parts, roundedBox } from '../../scene/geometry'
import { addTelling, type MakePart, openness } from './part'
import { ALONG_X } from './shapes'

/** How far the mark on the motor rises as the valve opens, in metres. */
const TRAVEL = 0.028

/**
 * The valve where the pressure of the refrigerant drops. The liquid comes in on the right and leaves
 * on the left. A small motor on top turns a needle, and a red mark shows how far it is open.
 */
export const makeExpansionValve: MakePart = (_request, materials) => {
  const still = new Parts()
  still.add('brass', roundedBox(0.075, 0.075, 0.075, 0.012))
  for (const side of [-1, 1]) {
    still.add('brass', cylinder(0.024, 0.03, 6), [side * 0.045, 0, 0], ALONG_X)
  }
  still.add('steel', cylinder(0.028, 0.07, 24), [0, 0.07, 0])
  still.add('blue', roundedBox(0.075, 0.075, 0.075, 0.01), [0, 0.14, 0])
  still.add('white', box(0.02, TRAVEL + 0.016, 0.002), [0, 0.14, 0.0385])
  still.add('black', cylinder(0.005, 0.04, 10), [0.02, 0.19, 0])
  const object = still.build(materials)
  const mark = addTelling(
    object,
    'valve-mark',
    new Parts().add('red', box(0.018, 0.005, 0.003)),
    materials,
  )
  let shown = 0
  const rise = (position: number) => {
    shown = position
    mark.position.set(0, 0.14 + (position - 0.5) * TRAVEL, 0.04)
  }
  rise(0)
  return {
    object,
    extent: { length: 0.12, height: 0.22, width: 0.08 },
    longerBy: 0,
    ports: { inlet: [0.06, 0, 0], outlet: [-0.06, 0, 0] },
    show: ({ position }) => {
      rise(position)
    },
    get seen() {
      return openness(shown)
    },
  }
}

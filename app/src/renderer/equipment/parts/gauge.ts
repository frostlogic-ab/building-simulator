import { box, cylinder, Parts } from '../../scene/geometry'
import { addTelling, type MakePart } from './part'
import { ALONG_Z, count } from './shapes'

const RADIUS = 0.045
/** The needle goes from the lower left over the top to the lower right. */
const [START, SWEEP] = [(-3 / 4) * Math.PI, 1.5 * Math.PI]

/** A round gauge with a needle. `position` is the share of its scale. */
export const makeGauge: MakePart = (_request, materials) => {
  const still = new Parts()
  still.add('steel', cylinder(RADIUS, 0.026, 40), undefined, ALONG_Z)
  still.add('white', cylinder(RADIUS * 0.88, 0.003, 40), [0, 0, 0.013], ALONG_Z)
  for (const i of count(11)) {
    const angle = START + (i / 10) * SWEEP
    const long = i % 5 === 0
    const at = [Math.sin(angle) * RADIUS * 0.74, Math.cos(angle) * RADIUS * 0.74, 0.0148] as const
    const mark = box(long ? 0.0022 : 0.0013, RADIUS * (long ? 0.2 : 0.12), 0.0006)
    still.add('black', mark, at, [0, 0, -angle])
  }
  still.add('brass', cylinder(0.008, 0.05, 12), [0, -RADIUS - 0.022, 0])
  still.add('brass', cylinder(0.013, 0.014, 6), [0, -RADIUS - 0.008, 0])

  const needle = new Parts()
  needle.add('red', box(0.0032, RADIUS * 0.9, 0.0012), [0, RADIUS * 0.28, 0])
  needle.add('black', cylinder(0.005, 0.004, 16), undefined, ALONG_Z)

  const object = still.build(materials)
  const moving = addTelling(object, 'needle', needle, materials, [0, 0, 0.017])
  let shown = 0
  const point = (position: number) => {
    shown = Math.min(1, Math.max(0, position))
    moving.rotation.z = -(START + shown * SWEEP)
  }
  point(0)
  return {
    object,
    extent: { length: 2 * RADIUS, height: 2 * RADIUS, width: 0.04 },
    longerBy: 0,
    ports: {},
    show: ({ position }) => {
      point(position)
    },
    get seen() {
      return shown < 0.005 ? 'at zero' : 'above zero'
    },
  }
}

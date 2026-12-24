import { box, cylinder, Parts, roundedBox } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'
import { ALONG_X, count } from './shapes'

/** The power in kW of an exchanger that is as large as these numbers. */
const DRAWN_FOR = 40
const [HEIGHT, WIDTH, PLATES] = [0.66, 0.26, 18]
/** From one plate to the next, and the thick plates at both ends, in metres. */
const [GAP, END] = [0.0085, 0.022]
/** How far the bolts and the pipes stand out. */
const OUT = 0.035

/**
 * Thin steel plates between two thick ones. One water goes in and out on the left, and the other on
 * the right. They pass each other in opposite directions. More power needs larger plates, and more.
 */
export const makePlates: MakePart = ({ sizes }, materials) => {
  const s = Math.min(3, Math.max(0.6, ((sizes['power'] ?? DRAWN_FOR) / DRAWN_FOR) ** 0.3))
  const [height, width, plates] = [HEIGHT * s, WIDTH * s, Math.round(PLATES * s)]
  const pack = plates * GAP
  const parts = new Parts()
  for (const i of count(plates)) {
    const x = (i + 0.5) * GAP - pack / 2
    const sheet = box(0.003, height * 0.93, width * 0.9)
    parts.add(i % 2 === 0 ? 'steel' : 'galvanised', sheet, [x, 0, 0])
    // The gasket between two plates
    parts.add('black', box(GAP, height * 0.9, width * 0.84), [x, 0, 0])
  }
  const side = pack / 2 + END / 2
  for (const x of [-side, side]) {
    parts.add('blue', roundedBox(END, height, width, 0.006), [x, 0, 0])
  }
  const long = pack + 2 * (END + OUT)
  for (const y of [-0.4, 0, 0.4]) {
    for (const z of [-0.43, 0.43]) {
      parts.add('steel', cylinder(0.006 * s, long, 10), [0, y * height, z * width], ALONG_X)
      for (const x of [-1, 1]) {
        const at = [x * (side + END / 2 + 0.006), y * height, z * width] as const
        parts.add('steel', cylinder(0.012 * s, 0.012, 6), at, ALONG_X)
      }
    }
  }
  const joint = long / 2
  const [high, low] = [height * 0.36, -height * 0.36]
  for (const x of [-1, 1]) {
    for (const y of [high, low]) {
      const at = [x * (joint - OUT / 2), y, 0] as const
      parts.add('brass', cylinder(0.021 * s, OUT, 6), at, ALONG_X)
      parts.add('steel', cylinder(0.03 * s, 0.006, 28), [x * (side + END / 2), y, 0], ALONG_X)
    }
  }
  return {
    ...stillPart(parts.build(materials), { length: long, height, width }),
    ports: {
      'primary-in': [-joint, high, 0],
      'primary-out': [-joint, low, 0],
      'secondary-in': [joint, low, 0],
      'secondary-out': [joint, high, 0],
    },
  }
}

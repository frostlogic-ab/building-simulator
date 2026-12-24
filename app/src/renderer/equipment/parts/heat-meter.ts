import { box, cylinder, Parts, roundedBox } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'
import { ALONG_Z, count } from './shapes'
import { valveDiameter } from './valve'

/** What measures the water in a pipe that goes up, with the box in front of it that counts the heat. */
export const makeHeatMeter: MakePart = ({ sizes }, materials) => {
  const r = Math.max(0.009, valveDiameter(sizes['kvs'] ?? 3) / 2)
  const half = r * 6
  const parts = new Parts()
  parts.add('brass', cylinder(r * 1.5, half * 1.7, 28))
  for (const side of [-1, 1]) {
    parts.add('brass', cylinder(r * 2.1, r * 1.5, 6), [0, side * (half - r * 0.75), 0])
  }
  const [width, height, depth] = [0.13, 0.15, 0.05]
  const face = r * 1.5 + 0.03 + depth
  parts.add('black', cylinder(0.02, 0.04, 20), [0, 0, r * 1.5 + 0.014], ALONG_Z)
  parts.add('casing', roundedBox(width, height, depth, 0.01), [0, 0, face - depth / 2])
  parts.add('dark', roundedBox(width * 0.84, 0.056, 0.004, 0.0015), [0, 0.034, face])
  parts.add('screen', box(width * 0.74, 0.04, 0.002), [0, 0.034, face + 0.002])
  // The digits of the energy that has passed
  for (const i of count(6)) {
    parts.add('dark', box(0.006, 0.014, 0.0008), [(i - 2.5) * 0.0125, 0.034, face + 0.0032])
  }
  parts.add('red', cylinder(0.006, 0.004, 20), [width * 0.28, -0.035, face + 0.001], ALONG_Z)
  for (const i of count(2)) {
    const at = [-width * 0.2, -0.028 - i * 0.014, face + 0.0005] as const
    parts.add('dark', box(0.05, 0.004, 0.001), at)
  }
  // The cables of the two thermometers
  for (const x of [-0.03, 0.03]) {
    parts.add('black', cylinder(0.006, 0.016, 12), [x, -height / 2 - 0.006, face - depth / 2])
  }
  return {
    ...stillPart(parts.build(materials), { length: width, height, width: 2 * face }),
    ports: { inlet: [0, -half, 0], outlet: [0, half, 0] },
  }
}

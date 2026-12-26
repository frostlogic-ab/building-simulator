import { cylinder, Parts, roundedBox, torus } from '../../scene/geometry'
import { addMoving, type MakePart, Turning } from './part'
import { ALONG_Z, count } from './shapes'
import { valveDiameter } from './valve'

/**
 * How fast the wheel turns at 1 l/s, in radians a second. Between two pictures it must turn less
 * than half of the way to its next vane, or it seems to turn backwards. At 60 pictures a second it
 * does so up to 2.6 l/s, which is more than all taps of the office together.
 */
const AT_ONE_LITRE = 10
const VANES = 7

/** A water meter in a pipe that goes up, with a red wheel behind its glass that the water turns. */
export const makeWaterMeter: MakePart = ({ sizes }, materials) => {
  const r = Math.max(0.009, valveDiameter(sizes['kvs'] ?? 5) / 2)
  const half = r * 6
  const dial = Math.max(r * 3.4, 0.07)
  const face = r * 1.4 + 0.045
  const still = new Parts()
  still.add('brass', cylinder(r * 1.4, half * 1.8, 28))
  for (const side of [-1, 1]) {
    still.add('brass', cylinder(r * 2, r * 1.6, 6), [0, side * (half - r * 0.8), 0])
  }
  // The round house with its dial, which looks to the front
  still.add('brass', cylinder(dial * 1.08, face * 1.5, 48), [0, 0, face * 0.2], ALONG_Z)
  still.add('blue', cylinder(dial * 1.12, 0.012, 48), [0, 0, face - 0.006], ALONG_Z)
  still.add('white', cylinder(dial * 0.98, 0.003, 48), [0, 0, face + 0.0005], ALONG_Z)
  still.add('steel', torus(dial * 1.02, dial * 0.06), [0, 0, face + 0.002])
  // The digits of all the water that has passed, above the wheel
  still.add('dark', roundedBox(dial * 1.1, dial * 0.28, 0.003, 0.001), [
    0,
    dial * 0.6,
    face + 0.002,
  ])
  for (const i of count(5)) {
    const at = [(i - 2) * dial * 0.2, dial * 0.6, face + 0.004] as const
    still.add(i < 4 ? 'white' : 'red', roundedBox(dial * 0.13, dial * 0.19, 0.001, 0.0004), at)
  }

  const wheel = new Parts()
  const [vane, thick] = [dial * 0.6, 0.004]
  wheel.add('red', cylinder(dial * 0.12, thick * 1.6, 20), [0, 0, 0], ALONG_Z)
  for (const i of count(VANES)) {
    const angle = (i / VANES) * Math.PI * 2
    const at = [Math.cos(angle) * vane * 0.55, Math.sin(angle) * vane * 0.55, 0] as const
    // One of them is another colour, so that a turn can be counted.
    const colour = i === 0 ? 'dark' : 'red'
    wheel.add(colour, roundedBox(vane * 0.9, dial * 0.085, thick, 0.001), at, [0, 0, angle])
  }
  const object = still.build(materials)
  const at = [0, -dial * 0.28, face + 0.005] as const
  const turning = new Turning(
    addMoving(object, 'meter-wheel', wheel, materials, at),
    'z',
    -AT_ONE_LITRE,
  )
  return {
    object,
    extent: { length: dial * 2.3, height: half * 2, width: 2 * face },
    longerBy: 0,
    ports: { inlet: [0, -half, 0], outlet: [0, half, 0] },
    show: ({ position }, seconds) => {
      turning.turn(position, seconds)
    },
    get seen() {
      return turning.seen
    },
  }
}

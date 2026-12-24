import { box, cylinder, Parts, roundedBox, torus } from '../../scene/geometry'
import { addMoving, type MakePart, Turning } from './part'
import { ALONG_Z, count } from './shapes'

/** How fast it turns in the picture at full speed, in radians a second. A real one is faster. */
const PUMP_SPEED = 14

/** A pump in a pipe that goes up. The fan that cools its motor shows how fast it turns. */
export const makePump: MakePart = ({ sizes }, materials) => {
  // Assumption: 0.5 l/s fits a pump in a pipe of 25 mm.
  const s = ((sizes['water-flow'] ?? 0.5) / 0.5) ** 0.4
  const still = new Parts()
  // The housing, with the pipe through it
  still.add('green', cylinder(0.062 * s, 0.05 * s, 40), undefined, ALONG_Z)
  still.add('green', torus(0.052 * s, 0.026 * s))
  still.add('green', cylinder(0.026 * s, 0.2 * s, 28), [0, 0, -0.004 * s])
  const half = 0.11 * s
  for (const side of [-1, 1]) {
    still.add('green', cylinder(0.034 * s, 0.018 * s, 28), [0, side * 0.09 * s, -0.004 * s])
    still.add('brass', cylinder(0.031 * s, 0.022 * s, 6), [0, side * half, -0.004 * s])
  }
  still.add('steel', cylinder(0.05 * s, 0.012 * s, 40), [0, 0, 0.034 * s], ALONG_Z)
  for (const i of count(4)) {
    const angle = Math.PI / 4 + (i * Math.PI) / 2
    const at = [Math.cos(angle) * 0.056 * s, Math.sin(angle) * 0.056 * s, 0.036 * s] as const
    still.add('steel', cylinder(0.006 * s, 0.014 * s, 6), at, ALONG_Z)
  }

  // The motor
  const motor = 0.095 * s
  still.add('green', cylinder(0.046 * s, 0.11 * s, 36), [0, 0, motor], ALONG_Z)
  for (const i of count(20)) {
    const angle = (i / 20) * Math.PI * 2
    const at = [Math.cos(angle) * 0.049 * s, Math.sin(angle) * 0.049 * s, motor] as const
    still.add('green', box(0.012 * s, 0.003 * s, 0.1 * s), at, [0, 0, angle])
  }
  still.add('dark', roundedBox(0.07 * s, 0.03 * s, 0.09 * s, 0.006 * s), [0, 0.066 * s, motor])
  still.add('screen', box(0.036 * s, 0.002, 0.024 * s), [0, 0.0815 * s, motor + 0.01 * s])

  // An open cover around the cooling fan
  const end = 0.165 * s
  still.add('dark', torus(0.05 * s, 0.006 * s), [0, 0, end])
  still.add('dark', torus(0.05 * s, 0.004 * s), [0, 0, end - 0.012 * s])
  for (const radius of [0.018, 0.034]) {
    still.add('steel', torus(radius * s, 0.0011 * s), [0, 0, end + 0.004 * s])
  }
  for (const i of count(3)) {
    const bar = box(0.1 * s, 0.002 * s, 0.002 * s)
    still.add('steel', bar, [0, 0, end + 0.003 * s], [0, 0, (i * Math.PI) / 3])
  }

  const turning = new Parts()
  turning.add('red', cylinder(0.011 * s, 0.012 * s, 20), undefined, ALONG_Z)
  for (const i of count(5)) {
    const angle = (i / 5) * Math.PI * 2
    const at = [Math.cos(angle) * 0.026 * s, Math.sin(angle) * 0.026 * s, 0] as const
    turning.add('aluminium', box(0.032 * s, 0.016 * s, 0.002 * s), at, [0.5, 0, angle])
  }

  const object = still.build(materials)
  const spinning = new Turning(
    addMoving(object, 'cooling-fan', turning, materials, [0, 0, end - 0.006 * s]),
    'z',
    PUMP_SPEED,
  )
  return {
    object,
    extent: { length: 0.13 * s, height: 0.24 * s, width: 0.36 * s },
    longerBy: 0,
    ports: { inlet: [0, -0.12 * s, -0.004 * s], outlet: [0, 0.12 * s, -0.004 * s] },
    show: ({ position }, seconds) => {
      spinning.turn(position, seconds)
    },
    get seen() {
      return spinning.seen
    },
  }
}

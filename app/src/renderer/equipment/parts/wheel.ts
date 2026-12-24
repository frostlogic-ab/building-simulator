import { box, cylinder, Parts, roundedBox, torus } from '../../scene/geometry'
import { addMoving, type MakePart, Turning } from './part'
import { ALONG_X, ALONG_Z, around, count, plateWithHole, ring, RING_ALONG_X } from './shapes'

/** How fast it turns at full speed, in radians a second: 11 turns a minute, as real ones do. */
export const WHEEL_SPEED = 1.15

const DEPTH = 0.2
const SPOKES = 8

/** A wheel that carries heat from one stream of air to the other. It fills the height of both. */
export const makeWheel: MakePart = ({ room }, materials) => {
  const radius = Math.min(room.height, room.width) * 0.485
  const scale = radius / 0.35
  const depth = DEPTH * Math.sqrt(scale)
  const length = depth + 0.06

  const still = new Parts()
  const [plate, front] = [length / 2 - 0.006, room.width / 2]
  for (const side of [-1, 1]) {
    still.add('galvanised', plateWithHole(room.width, room.height, 0.01, radius * 1.005), [
      side * plate,
      0,
      0,
    ])
    // The brush that keeps the air from going around the wheel
    still.add('black', torus(radius * 1.004, 0.007), [side * (plate + 0.006), 0, 0], RING_ALONG_X)
    // The beam that carries the shaft, between the two streams of air
    still.add('galvanised', box(0.012, 0.045, room.width), [side * (plate + 0.008), 0, 0])
    still.add('dark', roundedBox(0.03, 0.09, 0.09, 0.012), [side * (plate + 0.022), 0, 0])
    still.add('steel', cylinder(0.016, 0.02, 16), [side * (plate + 0.04), 0, 0], ALONG_X)
  }
  // The motor that turns it with a belt, low in the front corner
  const motor = [0, -room.height / 2 + 0.05 * scale, front - 0.06 * scale] as const
  still.add('dark', cylinder(0.036 * scale, depth * 0.6, 24), motor, ALONG_X)
  still.add('steel', cylinder(0.024 * scale, depth * 0.76, 20), motor, ALONG_X)

  // The belt, along the two lines that touch both the wheel and the motor
  const [rim, pulley, belt] = [radius * 0.992, 0.024 * scale, depth * 0.2]
  const apart = Math.hypot(motor[1], motor[2])
  const lean = Math.acos((rim - pulley) / apart)
  for (const side of [-1, 1]) {
    const angle = Math.atan2(motor[2], motor[1]) + side * lean
    const middle = around(0, (rim + pulley) / 2, angle)
    const at = [belt, middle[1] + motor[1] / 2, middle[2] + motor[2] / 2] as const
    const strip = box(0.02, 0.004, Math.sqrt(apart ** 2 - (rim - pulley) ** 2))
    still.add('black', strip, at, [angle, 0, 0])
  }

  const turning = new Parts()
  turning.add('honeycomb', cylinder(radius * 0.965, depth, 72), undefined, ALONG_X)
  turning.add('aluminium', ring(radius * 0.96, radius * 0.99, depth + 0.012, 72))
  turning.add('black', ring(radius * 0.985, radius * 0.996, 0.02, 72), [depth * 0.2, 0, 0])
  turning.add('steel', cylinder(radius * 0.11, depth + 0.018, 32), undefined, ALONG_X)
  turning.add('dark', cylinder(radius * 0.06, depth + 0.03, 24), undefined, ALONG_X)
  for (const side of [-1, 1]) {
    for (const i of count(SPOKES)) {
      const angle = (i / SPOKES) * Math.PI * 2
      const at = around(side * (depth / 2 + 0.002), radius * 0.53, angle)
      turning.add('aluminium', box(0.008, radius * 0.87, 0.013 * scale), at, [angle, 0, 0])
      const bolt = around(side * (depth / 2 + 0.007), radius * 0.91, angle)
      turning.add('steel', cylinder(0.007 * scale, 0.005, 6), bolt, ALONG_X)
    }
  }
  // The number plate of the wheel, which also lets the eye follow a slow turn
  turning.add(
    'blue',
    cylinder(radius * 0.05, 0.004, 24),
    around(depth / 2 + 0.003, radius * 0.75, Math.PI / SPOKES),
    ALONG_X,
  )

  // The lock of the plate, on the front
  still.add('steel', cylinder(0.008, 0.01, 12), [0, room.height * 0.4, front - 0.01], ALONG_Z)

  const object = still.build(materials)
  const spinning = new Turning(
    addMoving(object, 'heat-wheel', turning, materials),
    'x',
    WHEEL_SPEED,
  )
  return {
    object,
    extent: { length, height: room.height, width: room.width },
    longerBy: length - DEPTH - 0.06,
    ports: {},
    show: ({ position }, seconds) => {
      spinning.turn(position, seconds)
    },
    get seen() {
      return spinning.seen
    },
  }
}

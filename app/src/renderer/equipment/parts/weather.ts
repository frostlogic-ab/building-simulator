import { box, cylinder, Parts, roundedBox, sphere } from '../../scene/geometry'
import { addMoving, type MakePart, stillPart, Turning } from './part'
import { ALONG_X, count } from './shapes'

/** A pole on a foot, with an arm to both sides near its top and a box for the electronics. */
export const makeMast: MakePart = ({ room }, materials) => {
  const { length, height, width } = room
  const [bottom, arm] = [-height / 2, height * 0.33]
  const parts = new Parts()
  parts.add('galvanised', box(length * 0.9, 0.012, width * 0.9), [0, bottom + 0.006, 0])
  for (const x of [-0.35, 0.35]) {
    for (const z of [-0.35, 0.35]) {
      parts.add('steel', cylinder(0.008, 0.012, 6), [x * length, bottom + 0.018, z * width])
    }
  }
  const tall = arm - bottom + 0.05
  parts.add('galvanised', cylinder(0.02, tall, 24), [0, bottom + tall / 2, 0])
  parts.add('black', cylinder(0.021, 0.01, 24), [0, bottom + tall + 0.004, 0])
  parts.add('galvanised', cylinder(0.009, length * 0.82, 16), [0, arm, 0], ALONG_X)
  parts.add('steel', roundedBox(0.056, 0.036, 0.056, 0.004), [0, arm, 0])
  const depth = Math.min(0.09, width * 0.35)
  parts.add('casing', roundedBox(0.15, 0.2, depth, 0.01), [0, height * 0.02, 0.022 + depth / 2])
  parts.add('dark', box(0.05, 0.008, 0.002), [0, height * 0.06, 0.023 + depth])
  parts.add('black', cylinder(0.004, 0.36, 10), [0.012, arm - 0.2, 0.024])
  return stillPart(parts.build(materials), room)
}

/** White plates around a thermometer. The wind passes between them, but the sun does not. */
export const makeWeatherScreen: MakePart = ({ room }, materials) => {
  const radius = Math.min(room.length, room.width, 0.12) / 2
  const height = Math.min(room.height, 0.17)
  const parts = new Parts()
  const plates = 8
  for (const i of count(plates)) {
    const y = ((i + 0.5) / plates - 0.5) * height * 0.86
    const plate = cylinder(radius, (height / plates) * 0.5, 36, radius * 0.72)
    parts.add('white', plate, [0, y, 0])
  }
  parts.add('white', sphere(radius * 0.76, 28).scale(1, 0.3, 1), [0, height * 0.42, 0])
  parts.add('dark', cylinder(radius * 0.5, height * 0.86, 20))
  return stillPart(parts.build(materials), { length: 2 * radius, height, width: 2 * radius })
}

/** How fast it turns in the picture in a wind of 10 m/s, in radians a second. A real one is faster. */
const CUPS_SPEED = 11

/** Three cups on a pin. `position` is the wind as a share of 10 m/s, and can be more than 1. */
export const makeAnemometer: MakePart = ({ room }, materials) => {
  const reach = Math.min(room.length, room.width, 0.16) / 2
  const cup = reach * 0.34
  const height = Math.min(room.height, 0.14)
  const still = new Parts()
  still.add('dark', cylinder(0.009, height * 0.7, 20), [0, -height * 0.15, 0])
  still.add('dark', cylinder(0.014, height * 0.24, 24), [0, -height * 0.2, 0])
  const turning = new Parts()
  turning.add('dark', cylinder(0.011, height * 0.16, 20, 0.008))
  for (const i of count(3)) {
    const angle = (i / 3) * Math.PI * 2
    const middle = reach - cup
    const arm = cylinder(0.0025, middle, 8)
    const [x, z] = [Math.cos(angle), -Math.sin(angle)]
    turning.add(
      'steel',
      arm.rotateZ(Math.PI / 2),
      [(x * middle) / 2, 0, (z * middle) / 2],
      [0, angle, 0],
    )
    // Half a ball, that is open towards where the wind pushes it from
    const half = sphere(cup, 24).scale(1, 1, 0.62)
    turning.add('black', half, [x * middle, 0, z * middle], [0, angle, 0])
  }
  const object = still.build(materials)
  const at = [0, height * 0.27, 0] as const
  const cups = new Turning(addMoving(object, 'cups', turning, materials, at), 'y', CUPS_SPEED)
  return {
    object,
    extent: { length: 2 * reach, height, width: 2 * reach },
    longerBy: 0,
    ports: {},
    show: ({ position }, seconds) => {
      cups.turn(position, seconds)
    },
    get seen() {
      return cups.seen
    },
  }
}

/** A glass dome over a black plate that the sun warms. */
export const makeSunSensor: MakePart = ({ room }, materials) => {
  const radius = Math.min(room.length, room.width, 0.08) / 2
  const height = Math.min(room.height, radius * 1.9)
  const parts = new Parts()
  parts.add('white', cylinder(radius, height * 0.4, 36), [0, -height * 0.3, 0])
  parts.add('white', cylinder(radius * 0.8, height * 0.14, 36), [0, -height * 0.05, 0])
  parts.add('black', cylinder(radius * 0.34, height * 0.03, 28), [0, height * 0.03, 0])
  const dome = sphere(radius * 0.58, 28).scale(1, 0.8, 1)
  parts.add('glass', dome, [0, height * 0.03, 0])
  return stillPart(parts.build(materials), { length: 2 * radius, height, width: 2 * radius })
}

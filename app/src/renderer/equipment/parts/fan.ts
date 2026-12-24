import type { BufferGeometry } from 'three/webgpu'
import { box, cylinder, Parts, roundedBox, torus } from '../../scene/geometry'
import { addMoving, type MakePart, Turning } from './part'
import { ALONG_X, around, count, plateWithHole, QUARTER, slab, turned } from './shapes'

/**
 * How fast the fan turns in the picture at full speed, in radians a second. A real one turns more
 * than ten times as fast, and would look as if it stood still or went backwards.
 */
export const FAN_SPEED = 17

const BLADES = 7

/**
 * The diameter of the wheel, for an air flow in l/s. Assumption: 250 mm for 150 l/s, as common
 * fans with blades that lean backwards. Larger fans have faster air.
 */
export const fanDiameter = (airFlow: number) => 0.25 * (airFlow / 150) ** 0.4

/** The diameter of the motor, for a power in W. Its volume follows its power. */
const motorDiameter = (power: number) => 0.125 * (power / 86) ** (1 / 3)

/** The part of the length that equipment.json leaves room for: that of a fan for 150 l/s. */
const USUAL_LENGTH = 0.36

/** A fan without a housing, behind a wall with a round inlet. Its motor is on the same shaft. */
export const makeFan: MakePart = ({ sizes, room, flow }, materials) => {
  const { 'air-flow': airFlow = 150, pressure = 286, efficiency = 50 } = sizes
  const d = Math.min(fanDiameter(airFlow), Math.min(room.height, room.width) * 0.86)
  const motor = motorDiameter(((airFlow / 1000) * pressure) / (efficiency / 100))
  const wheel = d * 0.34
  const motorLength = motor * 1.15
  const length = 0.02 + d * 0.1 + wheel + 0.03 + motorLength + 0.02
  /** From the distance behind the wall with the inlet to the place in the part. */
  const x = (behind: number) => flow * (behind - length / 2)
  const floor = -room.height / 2

  const still = new Parts()
  still.add('galvanised', plateWithHole(room.width, room.height, 0.012, d * 0.4), [x(0.006), 0, 0])
  // The inlet narrows, so that the air enters without a whirl.
  const inlet = turned([
    [d * 0.31, 0],
    [d * 0.32, 0],
    [d * 0.345, -d * 0.09],
    [d * 0.43, -d * 0.13],
    [d * 0.43, -d * 0.145],
    [d * 0.335, -d * 0.1],
  ])
  still.add('copper', inlet, [x(d * 0.12), 0, 0], flow === 1 ? undefined : [0, Math.PI, 0])
  for (const i of count(8)) {
    const at = around(x(-0.002), d * 0.45, (i * Math.PI) / 4 + 0.2)
    still.add('steel', cylinder(0.006, 0.006, 6), at, ALONG_X)
  }

  const motorAt = x(0.02 + d * 0.1 + wheel + 0.03 + motorLength / 2)
  still.add('dark', cylinder(motor * 0.44, motorLength, 32), [motorAt, 0, 0], ALONG_X)
  for (const i of count(24)) {
    const angle = (i / 24) * Math.PI * 2
    const rib = box(motorLength * 0.86, motor * 0.09, 0.0035)
    still.add('dark', rib, around(motorAt, motor * 0.46, angle), [angle, 0, 0])
  }
  const cap = motorAt + (flow * motorLength) / 2
  still.add('dark', cylinder(motor * 0.4, 0.016, 32), [cap, 0, 0], ALONG_X)
  still.add('steel', cylinder(motor * 0.1, 0.02, 16), [cap + flow * 0.006, 0, 0], ALONG_X)
  // The box where the cable goes in, and the plate with its data
  still.add('dark', roundedBox(motor * 0.6, motor * 0.26, motor * 0.5, 0.006), [
    motorAt,
    motor * 0.6,
    0,
  ])
  still.add('aluminium', box(motor * 0.4, motor * 0.16, 0.002), [motorAt, 0, motor * 0.505])

  // A stand from the motor to rails on rubber feet
  const stand = -motor * 0.5 - floor
  still.add('galvanised', box(motorLength * 0.8, 0.008, motor * 0.9), [motorAt, -motor * 0.5, 0])
  for (const side of [-1, 1]) {
    const z = side * motor * 0.42
    still.add('galvanised', box(motorLength * 0.8, stand - 0.03, 0.006), [
      motorAt,
      floor + 0.03 + (stand - 0.03) / 2,
      z,
    ])
    const rail = length * 0.94
    still.add('galvanised', box(rail, 0.018, 0.035), [x(length * 0.52), floor + 0.03, z])
    for (const end of [0.12, 0.88]) {
      still.add('black', cylinder(0.014, 0.022, 16), [x(length * end), floor + 0.011, z])
    }
  }

  const turning = new Parts()
  const back = flow * wheel * 0.5
  turning.add('steel', cylinder(d / 2, 0.004, 56), [back, 0, 0], ALONG_X)
  turning.add('steel', cylinder(d * 0.11, wheel * 0.4, 24), [back * 0.7, 0, 0], ALONG_X)
  turning.add('dark', cylinder(d * 0.05, wheel * 0.55, 16), [back * 0.6, 0, 0], ALONG_X)
  const cover = turned([
    [d * 0.35, -wheel * 0.5],
    [d * 0.36, -wheel * 0.5],
    [d * 0.4, -wheel * 0.4],
    [d * 0.502, -wheel * 0.3],
    [d * 0.502, -wheel * 0.285],
    [d * 0.39, -wheel * 0.37],
  ])
  turning.add('steel', cover, undefined, flow === 1 ? undefined : [0, Math.PI, 0])
  turning.add('steel', torus(d * 0.5, 0.003), [-back * 0.58, 0, 0], [0, QUARTER, 0])
  const blade = fanBlade(d, wheel * 0.82, flow)
  for (const i of count(BLADES)) {
    turning.add('blue', blade, [back * 0.17, 0, 0], [(i / BLADES) * Math.PI * 2, 0, 0])
  }

  const object = still.build(materials)
  const middle = x(0.02 + d * 0.1 + wheel / 2)
  const spinning = new Turning(
    addMoving(object, 'fan-wheel', turning, materials, [middle, 0, 0]),
    'x',
    FAN_SPEED * flow,
  )
  return {
    object,
    extent: { length, height: room.height, width: room.width },
    longerBy: length - USUAL_LENGTH,
    ports: {},
    show: ({ position }, seconds) => {
      spinning.turn(position, seconds)
    },
    get seen() {
      return spinning.seen
    },
  }
}

/** One blade, from the inlet of the wheel to its rim. Its tip stays behind as the wheel turns. */
function fanBlade(d: number, width: number, flow: 1 | -1): BufferGeometry {
  const steps = 10
  const side = (offset: number) =>
    count(steps + 1).map((i): [number, number] => {
      const t = i / steps
      const radius = d * (0.2 + 0.292 * t) + offset * 0.3
      const angle = -flow * (1.05 * t - 0.28 * t * t) + (flow * offset) / radius
      return [Math.sin(angle) * radius, Math.cos(angle) * radius]
    })
  const outline = [...side(0), ...side(0.0045).reverse()]
  // The outline has to go against the clock.
  return slab(flow === 1 ? outline : outline.reverse(), width).rotateY(QUARTER)
}

import { Color, Mesh, Vector3 } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { box, cylinder, Parts, roundedBox } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { type EquipmentModel, standInPlace } from './model'
import { ALONG_X, count } from './parts/shapes'
import type { EquipmentType } from './type'

/** The body, from the 3D design, in metres. `look` in equipment.json has the box around all of it. */
const [WIDTH, HEIGHT, DEPTH] = [0.95, 0.5, 0.12]
const MIDDLE = 0.42
/** The frame around the opening in the front. */
const FRAME = 0.045
const BARS = 14
/** The knob of the thermostat, on top. */
const KNOB = new Vector3(0.4, MIDDLE + HEIGHT / 2 + 0.02, 0)

/** The height with the knob. */
const TOP = 0.71

/** One rod gives about so much, so a larger heater has more of them. */
const KW_PER_ROD = 0.75
const [FEWEST, MOST] = [2, 8]

/** A rod that is off, and one at the full power of the heater. */
const COLD = new Color(0x15100e)
const HOT = new Color(0xff4310).multiplyScalar(3.2)

/** Below this share of its full power, nobody could see the glow. */
const VISIBLE = 0.01

/** How many rods a heater of so many kW has. */
export const rodsFor = (power: number): number =>
  Math.min(MOST, Math.max(FEWEST, Math.round(power / KW_PER_ROD)))

/**
 * Whether equipment of this type is an electric heater and nothing else, with a box around it that
 * this drawing fits in. A type of the user's own can be of any size.
 */
export const isElectricHeater = ({ body, look: { size } }: EquipmentType): boolean =>
  body.length === 1 &&
  body[0]?.type === 'electric-heater' &&
  Math.abs(size.width_m - WIDTH) < 0.01 &&
  Math.abs(size.height_m - TOP) < 0.01

/** A heater on two feet. Its rods glow as strongly as the power that it really gives. */
export function createElectricHeater(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const size = equipment.sizes?.['power']?.value
  const fullPower = typeof size === 'number' && size > 0 ? size : 2

  const still = new Parts()
  still.add('dark', roundedBox(WIDTH, HEIGHT, DEPTH / 2, 0.015), [0, MIDDLE, -DEPTH / 4])
  for (const side of [-1, 1]) {
    const across = roundedBox(WIDTH, FRAME, DEPTH, 0.012)
    still.add('dark', across, [0, MIDDLE + (side * (HEIGHT - FRAME)) / 2, 0])
    const upright = roundedBox(FRAME, HEIGHT, DEPTH, 0.012)
    still.add('dark', upright, [(side * (WIDTH - FRAME)) / 2, MIDDLE, 0])
    still.add('black', box(0.06, 0.06, 0.34), [side * 0.34, 0.03, 0])
    still.add('black', box(0.03, MIDDLE - HEIGHT / 2, 0.05), [
      side * 0.34,
      (MIDDLE - HEIGHT / 2) / 2 + 0.02,
      0,
    ])
  }
  const inside = { width: WIDTH - 2 * FRAME, height: HEIGHT - 2 * FRAME }
  // Behind the rods. It is black, so that they stand out.
  still.add('black', box(inside.width, inside.height, 0.004), [0, MIDDLE, 0.002])
  for (const i of count(BARS)) {
    const x = ((i + 0.5) / BARS - 0.5) * inside.width
    still.add('steel', box(0.005, inside.height, 0.005), [x, MIDDLE, DEPTH / 2 - 0.006])
  }
  still.add('red', cylinder(0.03, 0.04, 28), KNOB.toArray())
  const object = still.build(materials)

  const rods = new Parts()
  const rodCount = rodsFor(fullPower)
  for (const i of count(rodCount)) {
    const y = MIDDLE + ((i + 0.5) / rodCount - 0.5) * inside.height
    rods.add('signal', cylinder(0.009, inside.width - 0.03, 14), [0, y, 0.026], ALONG_X)
  }
  const glowing = rods.build(materials)
  glowing.name = 'rods'
  object.add(glowing)

  const colour = COLD.clone()
  for (const rod of glowing.children) if (rod instanceof Mesh) rod.userData['signal'] = colour

  const model = standInPlace(equipment, type, object, [], {})
  // The power is that of the rods, and the thermostat feels the room.
  const places = { rods: new Vector3(-0.25, MIDDLE, 0.03), thermostat: KNOB.clone() }
  const sensors = type.sensors.map(({ id, measures }) => ({
    id,
    at: places[typeof measures === 'string' ? 'thermostat' : 'rods']
      .clone()
      .applyMatrix4(object.matrixWorld),
  }))

  let share = 0
  return {
    ...model,
    sensors,
    update: (readings) => {
      const power = readings.number(`${equipment.id}/power`) ?? 0
      share = Math.min(1, Math.max(0, power / fullPower))
      colour.lerpColors(COLD, HOT, share)
    },
    describe: () => {
      const glow = share < VISIBLE ? 'dark' : `glowing at ${String(Math.round(share * 100))} %`
      return `${equipment.name}: ${glow}`
    },
  }
}

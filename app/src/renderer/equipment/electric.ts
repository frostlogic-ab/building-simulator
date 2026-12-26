import type { Equipment } from '../../shared/api'
import { box, cylinder, Parts, roundedBox } from '../scene/geometry'
import { type Materials, setLight } from '../scene/materials'
import { isLighting, isSockets } from './electricity'
import { type EquipmentModel, standInPlace } from './model'
import { ALONG_Z, count } from './parts/shapes'
import type { EquipmentType } from './type'

type Draw = (still: Parts, size: EquipmentType['look']['size']) => void

const hasPart = (type: EquipmentType, part: string): boolean =>
  type.body.length === 1 && type.body[0]?.type === part

/** The drawing of small electric equipment. `undefined` for anything else. */
function drawingOf(type: EquipmentType): Draw | undefined {
  // One that also has a pipe, or shapes of its own, is something else.
  if (type.look.shapes.length > 0 || type.connections.some(({ medium }) => medium === 'water')) {
    return undefined
  }
  if (hasPart(type, 'electricity-supply')) return drawSupply
  if (hasPart(type, 'electricity-meter')) return drawMeter
  if (isLighting(type)) return drawLamp
  if (isSockets(type)) return drawSockets
  return undefined
}

export const isElectric = (type: EquipmentType): boolean => drawingOf(type) !== undefined

/** A lamp, sockets, a meter, or the cabinet where the electricity comes in. */
export function createElectric(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const still = new Parts()
  drawingOf(type)?.(still, type.look.size)
  const object = still.build(materials)
  const model = standInPlace(equipment, type, object, [], {})
  if (!isLighting(type)) return model
  let level = 1
  return {
    ...model,
    update: (readings) => {
      level = readings.light?.(equipment.id) ?? 0
      setLight(object, level)
    },
    describe: () => {
      const light = level < 0.01 ? 'dark' : `lit at ${String(Math.round(level * 100))} %`
      return `${equipment.name}: ${light}`
    },
  }
}

/** The cabinet at the wall that the cable from the street comes to. */
const drawSupply: Draw = (still, { width_m: w, height_m: h, depth_m: d }) => {
  const front = d / 2
  still.add('casing', roundedBox(w, h - 0.04, d - 0.02, 0.012), [0, h / 2 + 0.02, -0.01])
  still.add('black', box(w - 0.03, 0.04, d - 0.05), [0, 0.02, -0.01])
  still.add('dark', box(w * 0.6, h * 0.3, 0.012), [0, h * 0.7, front - 0.008])
  // A red lever for the whole building, which the network in the street looks after
  still.add('red', roundedBox(0.05, h * 0.2, 0.04, 0.01), [0, h * 0.7, front])
  // The yellow plate that warns of high voltage
  still.add('ochre', box(0.13, 0.11, 0.004), [0, h * 0.34, front - 0.007])
  still.add(
    'black',
    box(0.014, 0.05, 0.002),
    [0.006, h * 0.34 + 0.012, front - 0.0045],
    [0, 0, -0.4],
  )
  still.add(
    'black',
    box(0.014, 0.05, 0.002),
    [-0.006, h * 0.34 - 0.014, front - 0.0045],
    [0, 0, -0.4],
  )
  still.add('black', box(0.012, 0.08, 0.02), [w / 2 - 0.05, h * 0.5, front])
}

/** A box on the wall with a screen that counts. */
const drawMeter: Draw = (still, { width_m: w, height_m: h, depth_m: d }) => {
  const front = d / 2
  still.add('casing', roundedBox(w, h, d - 0.01, 0.01), [0, h / 2, -0.005])
  still.add('black', roundedBox(w * 0.76, h * 0.34, 0.008, 0.003), [0, h * 0.68, front - 0.003])
  still.add('screen', box(w * 0.66, h * 0.26, 0.002), [0, h * 0.68, front + 0.002])
  still.add('dark', box(w * 0.46, h * 0.06, 0.0006), [-w * 0.06, h * 0.71, front + 0.0033])
  still.add('dark', box(w * 0.3, h * 0.02, 0.0006), [-w * 0.14, h * 0.62, front + 0.0033])
  for (const k of count(2)) {
    const at = [(k - 0.5) * w * 0.3, h * 0.34, front + 0.001] as const
    still.add('dark', cylinder(w * 0.05, 0.006, 20), at, ALONG_Z)
  }
  still.add('black', box(w * 0.7, h * 0.1, 0.012), [0, h * 0.12, front - 0.003])
}

/** A flat lamp under the ceiling. */
const drawLamp: Draw = (still, { width_m: w, height_m: h, depth_m: d }) => {
  still.add('white', roundedBox(w, h * 0.7, d, 0.006), [0, h * 0.65, 0])
  still.add('lamp', box(w - 0.06, h * 0.3, d - 0.06), [0, h * 0.18, 0])
}

/** A plate on the wall with two sockets. */
const drawSockets: Draw = (still, { width_m: w, height_m: h, depth_m: d }) => {
  still.add('white', roundedBox(w, h, Math.min(d, 0.02), 0.005), [0, h / 2, -d / 2 + 0.01])
  const front = -d / 2 + 0.02
  for (const side of [-1, 1]) {
    const x = side * w * 0.23
    still.add('casing', cylinder(h * 0.34, 0.004, 28), [x, h / 2, front], ALONG_Z)
    for (const pin of [-1, 1]) {
      const at = [x + pin * h * 0.11, h / 2, front + 0.002] as const
      still.add('black', cylinder(h * 0.04, 0.002, 12), at, ALONG_Z)
    }
  }
}

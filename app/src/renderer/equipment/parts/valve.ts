import { box, cylinder, Parts, roundedBox } from '../../scene/geometry'
import { addMoving, addTelling, type MakePart, openness, stillPart } from './part'
import { ALONG_Z, count, QUARTER } from './shapes'

/** The diameter of the pipe that fits a valve with this kvs in m³/h, in metres. */
export const valveDiameter = (kvs: number) => Math.max(0.015, 0.008 * Math.sqrt(kvs))

/** A check valve in a pipe that goes up and down, with an arrow for the only way through it. */
export const makeCheckValve: MakePart = ({ sizes }, materials) => {
  const r = Math.max(valveDiameter(sizes['kvs'] ?? 1) / 2, 0.008)
  const [body, half] = [r * 1.9, r * 4.2]
  const still = new Parts()
  still.add('brass', cylinder(body, half * 1.3, 28))
  for (const side of [-1, 1]) {
    still.add('brass', cylinder(body * 1.15, r * 1.6, 6), [0, side * (half - r * 0.8), 0])
  }
  still.add('black', box(r * 0.5, r * 2.4, 0.002), [0, r * 0.7, body])
  still.add('black', cylinder(r * 0.1, r * 1.5, 3, r * 1.1), [0, -r * 1.2, body - r * 0.3])
  const ports = { inlet: [0, half, 0], outlet: [0, -half, 0] } as const
  const extent = { length: body * 2.3, height: half * 2, width: body * 2.3 }
  return { ...stillPart(still.build(materials), extent), ports }
}

/**
 * A valve in a pipe that goes up and down. A motor sits on a control valve, with a mark that rises
 * as it opens. A valve for a hand has a lever, which is along the pipe when it is open.
 */
export const makeValve: MakePart = ({ sizes, byHand }, materials) => {
  const d = sizes['diameter'] ? sizes['diameter'] / 1000 : valveDiameter(sizes['kvs'] ?? 1)
  // Small valves are bulky for their pipe.
  const r = Math.max(d / 2, 0.008)
  const body = r * 1.75
  const half = r * 4.2

  const still = new Parts()
  still.add('brass', cylinder(body, half * 1.3, 28))
  for (const side of [-1, 1]) {
    still.add('brass', cylinder(body * 1.22, r * 1.6, 6), [0, side * (half - r * 0.8), 0])
    still.add('brass', cylinder(body * 1.08, r * 0.5, 28), [0, side * half * 0.62, 0])
  }

  const extent = { length: body * 2.6, height: half * 2, width: body * 2.6 }
  const ports = { inlet: [0, half, 0], outlet: [0, -half, 0] } as const

  const moving = new Parts()
  if (byHand) {
    still.add('brass', cylinder(r * 0.8, body * 0.9, 20), [0, 0, body * 1.3], ALONG_Z)
    const lever = r * 9
    moving.add('steel', cylinder(r * 0.5, r * 0.7, 6), [0, 0, r * 0.2], ALONG_Z)
    moving.add('red', roundedBox(r * 1.5, lever, 0.004, 0.0015), [0, lever * 0.36, 0])
    moving.add('red', roundedBox(r * 1.9, lever * 0.5, 0.008, 0.003), [0, lever * 0.6, 0.002])
    const object = still.build(materials)
    const at = [0, 0, body * 1.85] as const
    const handle = addMoving(object, 'lever', moving, materials, at)
    let shown = 0
    const turn = (position: number) => {
      shown = position
      handle.rotation.z = -(1 - position) * QUARTER
    }
    turn(1)
    return {
      object,
      extent,
      longerBy: 0,
      ports,
      show: ({ position }) => {
        turn(position)
      },
      get seen() {
        return openness(shown)
      },
    }
  }

  // The motor stands out to the front, on a yoke around the stem.
  const m = Math.max(1, r / 0.0095)
  const [yoke, box0] = [body + 0.03 * m, body + 0.055 * m]
  still.add('brass', cylinder(r * 1.3, 0.02 * m, 6), [0, 0, body + 0.004], ALONG_Z)
  for (const side of [-1, 1]) {
    still.add('steel', box(0.005 * m, 0.012 * m, 0.045 * m), [side * 0.017 * m, 0, yoke])
  }
  still.add('casing', roundedBox(0.075 * m, 0.1 * m, 0.075 * m, 0.012 * m), [
    0,
    0,
    box0 + 0.036 * m,
  ])
  still.add('dark', roundedBox(0.05 * m, 0.062 * m, 0.004, 0.0015), [
    0,
    0.008 * m,
    box0 + 0.0745 * m,
  ])
  still.add('screen', box(0.036 * m, 0.014 * m, 0.002), [0, 0.026 * m, box0 + 0.077 * m])
  // The scale for the mark
  const travel = 0.026 * m
  const face = box0 + 0.077 * m
  for (const i of count(5)) {
    const y = -0.019 * m + (i / 4) * travel
    still.add('white', box(0.006 * m, 0.0012 * m, 0.001), [-0.012 * m, y, face])
  }
  still.add('black', cylinder(0.0035 * m, 0.05 * m, 10), [0.02 * m, -0.07 * m, box0 + 0.03 * m])

  moving.add('red', box(0.018 * m, 0.0032 * m, 0.003), [0.004 * m, 0, 0])
  const object = still.build(materials)
  const mark = addTelling(object, 'valve-mark', moving, materials)
  let shown = 0
  const rise = (position: number) => {
    shown = position
    mark.position.set(0, -0.019 * m + position * travel, face)
  }
  rise(0)
  return {
    object,
    extent: { ...extent, length: 0.075 * m, width: 2 * face },
    longerBy: 0,
    ports,
    show: ({ position }) => {
      rise(position)
    },
    get seen() {
      return openness(shown)
    },
  }
}

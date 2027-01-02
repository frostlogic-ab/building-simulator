import { box, cylinder, Parts, roundedBox } from '../../scene/geometry'
import { addTelling, type MakePart, openness, stillPart } from './part'
import { ALONG_X, count } from './shapes'

/** The shortest and the longest one, in metres, and how much each kW adds. */
const [SHORTEST, LONGEST, PER_KW] = [0.42, 1.35, 0.68]
/** Each of the two panels, and how far the middle of each is from that of the radiator. */
const [PANEL, FROM_MIDDLE] = [0.012, 0.03]
/** From one upright channel to the next, as they are pressed into the panels. */
const CHANNELS = 0.075

/** How far in from the edges of a panel the water goes. */
export const EDGE = 0.045
/** Where the water is in the front panel, from the middle of the radiator to the front. */
export const WATER_IN_PANEL = FROM_MIDDLE + PANEL / 2 + 0.0005

export const radiatorLength = (power: number, room: number): number =>
  Math.min(LONGEST, room, Math.max(SHORTEST, 0.32 + PER_KW * power))

/** Where the channels are along a radiator of this length, from its middle. */
export function channelsOf(length: number): number[] {
  const free = length - 2 * EDGE
  const pieces = Math.max(2, Math.round(free / CHANNELS))
  return count(pieces + 1).map((i) => (i / pieces - 0.5) * free)
}

/** Two steel panels with folded plates between them, and a grille on top where the warm air leaves. */
export const makeRadiator: MakePart = ({ sizes, room }, materials) => {
  const length = radiatorLength(sizes['power'] ?? 1.5, room.length)
  const height = Math.min(0.5, room.height)
  const parts = new Parts()
  for (const side of [-1, 1]) {
    const at = [0, 0, side * FROM_MIDDLE] as const
    parts.add('white', roundedBox(length, height, PANEL, 0.005), at)
    // The rims where the two sheets of a panel are welded together
    for (const y of [-1, 1]) {
      const rim = box(length - 0.012, 0.004, 0.002)
      const up = y * (height / 2 - 0.016)
      parts.add('casing', rim, [0, up, side * (FROM_MIDDLE + PANEL / 2)])
    }
    // The cover at the end
    parts.add('white', box(0.003, height * 0.94, 0.05), [side * (length / 2 - 0.004), 0, 0])
  }
  const folds = Math.round(length / 0.03)
  for (const i of count(folds)) {
    const x = ((i + 0.5) / folds - 0.5) * (length - 0.03)
    parts.add('casing', box(0.0012, height * 0.84, 0.046), [x, 0, 0])
  }
  const top = height / 2 - 0.003
  for (const i of count(5)) {
    parts.add('white', box(length - 0.008, 0.005, 0.0025), [0, top, (i - 2) * 0.0092])
  }
  for (const i of count(Math.round(length / 0.09) + 1)) {
    const x = (i / Math.round(length / 0.09) - 0.5) * (length - 0.012)
    parts.add('white', box(0.003, 0.004, 0.046), [x, top, 0])
  }
  return stillPart(parts.build(materials), { length, height, width: 2 * WATER_IN_PANEL + 0.012 })
}

/** How far the pin of the motor moves, in metres. */
const TRAVEL = 0.014

/**
 * The valve where the water enters a radiator. The small motor on it lets go of a pin when it warms
 * up, and the red ring moves out as the valve opens.
 */
export const makeRadiatorValve: MakePart = (_request, materials) => {
  const still = new Parts()
  still.add('brass', cylinder(0.0115, 0.04, 6), [0, -0.012, 0])
  still.add('brass', cylinder(0.012, 0.034, 20), [0.008, 0.004, 0], ALONG_X)
  still.add('steel', cylinder(0.0145, 0.01, 6), [0.03, 0.004, 0], ALONG_X)
  still.add('steel', cylinder(0.017, 0.01, 28), [-0.014, 0.004, 0], ALONG_X)
  // The pin, with the ring on it, and the motor behind them
  still.add('white', cylinder(0.0135, 0.026, 24), [-0.03, 0.004, 0], ALONG_X)
  still.add('white', cylinder(0.023, 0.038, 36), [-0.061, 0.004, 0], ALONG_X)
  still.add('white', cylinder(0.023, 0.006, 36, 0.019), [-0.083, 0.004, 0], ALONG_X)
  still.add('black', cylinder(0.0035, 0.03, 10), [-0.066, -0.03, 0])
  const moving = new Parts().add('red', cylinder(0.0165, 0.005, 32), undefined, ALONG_X)
  const object = still.build(materials)
  const mark = addTelling(object, 'valve-mark', moving, materials)
  let shown = 0
  const move = (position: number) => {
    shown = position
    mark.position.set(-0.022 - position * TRAVEL, 0.004, 0)
  }
  move(0)
  return {
    object,
    extent: { length: 0.12, height: 0.05, width: 0.046 },
    longerBy: 0,
    ports: { inlet: [0, -0.032, 0], outlet: [0.035, 0.004, 0] },
    show: ({ position }) => {
      move(position)
    },
    get seen() {
      return openness(shown)
    },
  }
}

import { box, cylinder, Parts, pipe } from '../../scene/geometry'
import type { MakePart } from './part'
import { ALONG_Z, bend, count } from './shapes'

/** Between the tubes, along the air and upwards. */
const ROW = 0.03
const PITCH = 0.044
/** Real fins are 2 to 3 mm apart, which would only shimmer in the picture. */
const FIN_PITCH = 0.0075
const TUBE = 0.0062

/** What a coil passes on for each degree and cubic metre, in W. Assumption: at a low air speed. */
const HEAT_TRANSFER = 6000

const LONGEST = 0.8
/** The length of a coil for 4 kW and 150 l/s, which is what equipment.json leaves room for. */
const USUAL_LENGTH = 0.09

/**
 * How deep the fins are, in metres along the air. The coil has to pass on its power with the
 * temperatures and the air flow that it is made for, on a front of so many square metres.
 */
export function coilDepth(sizes: Readonly<Record<string, number>>, front: number): number {
  const {
    power = 4,
    'air-flow': airFlow = 150,
    'air-in': airIn = 5,
    'water-in': waterIn = 65,
    'water-out': waterOut = 40,
  } = sizes
  const airOut = airIn + (power * 1000) / (airFlow * 1.2 * 1.006)
  const [warm, cold] = [waterIn - airOut, waterOut - airIn]
  // The air cannot get warmer than the water. Such a coil would never be large enough.
  if (Math.min(warm, cold) <= 0.5) return LONGEST
  const same = Math.abs(warm - cold) < 0.01
  const difference = same ? warm : (warm - cold) / Math.log(warm / cold)
  const volume = (power * 1000) / difference / HEAT_TRANSFER
  return Math.min(LONGEST, Math.max(ROW, volume / front))
}

/** Copper tubes with water, through many thin fins that the air passes between. */
export const makeCoil: MakePart = ({ sizes, room, flow }, materials) => {
  const depth = coilDepth(sizes, room.width * room.height)
  const rows = Math.max(1, Math.round(depth / ROW))
  const length = depth + 0.03
  // In front of the fins there is room for the bends and the headers.
  const [back, front] = [-room.width / 2 + 0.03, room.width / 2 - 0.1]
  const [wide, middle] = [front - back, (front + back) / 2]
  const high = room.height - 0.05
  const header = Math.min(0.03, 0.014 * Math.sqrt((sizes['power'] ?? 4) / 4))

  const still = new Parts()
  for (const side of [-1, 1]) {
    still.add('galvanised', box(length, 0.02, room.width), [0, side * (high / 2 + 0.014), 0])
  }
  for (const z of [front, back]) still.add('galvanised', box(length, high, 0.004), [0, 0, z])
  for (const side of [-1, 1]) {
    const x = side * (length / 2 - 0.004)
    still.add('galvanised', box(0.008, room.height, 0.03), [x, 0, back - 0.015])
    still.add('galvanised', box(0.008, room.height, 0.025), [x, 0, front + 0.012])
  }
  const fins = Math.floor((wide - 0.01) / FIN_PITCH)
  const fin = box(depth, high, 0.0009)
  for (const i of count(fins)) {
    still.add('aluminium', fin, [0, 0, back + 0.006 + (i + 0.5) * FIN_PITCH])
  }

  // An even number of tubes above each other, joined two by two
  const tubes = Math.floor(high / PITCH / 2) * 2
  const y = (tube: number) => (tube - (tubes - 1) / 2) * PITCH
  const x = (row: number) => (row - (rows - 1) / 2) * (depth / rows)
  const tube = cylinder(TUBE, wide + 0.02, 10)
  const joint = bend(PITCH / 2, TUBE)
  for (const row of count(rows)) {
    for (const i of count(tubes)) {
      still.add('copper', tube, [x(row), y(i), middle], ALONG_Z)
      if (i % 2 === 0) still.add('copper', joint, [x(row), y(i) + PITCH / 2, front + 0.01])
    }
  }

  // The water enters where the air leaves, and comes back out where the air enters.
  const z = front + 0.05
  const away = Math.max(depth / 2, 0.02) + header + 0.012
  const [inlet, outlet] = [flow * away, -flow * away]
  for (const at of [inlet, outlet]) {
    still.add('copper', cylinder(header, high * 0.94, 20), [at, 0, z])
    for (const end of [-1, 1]) {
      still.add('copper', cylinder(header * 1.12, 0.012, 20), [at, end * high * 0.47, z])
    }
    const nearest = Math.sign(at) * Math.abs(x(0))
    for (const i of count(tubes / 2)) {
      const height = y(i * 2) + PITCH / 2
      const stub = pipe(
        [
          [nearest, height, front],
          [nearest, height, z],
          [at, height, z],
        ],
        TUBE,
        0.02,
        8,
      )
      still.add('copper', stub)
    }
  }
  // Air is let out at the top, and water at the bottom.
  still.add('brass', cylinder(0.007, 0.022, 10), [inlet, high * 0.47 + 0.012, z])
  still.add('brass', cylinder(0.007, 0.022, 10), [outlet, high * 0.47 + 0.012, z])

  const reach = Math.max(length, 2 * (away + header))
  return {
    object: still.build(materials),
    extent: { length: reach, height: room.height, width: room.width },
    longerBy: depth + 0.03 - USUAL_LENGTH,
    ports: { inlet: [inlet, high * 0.2, z], outlet: [outlet, -high * 0.2, z] },
    show: () => undefined,
    seen: '',
  }
}

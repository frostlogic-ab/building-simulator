import type { Point } from '../polyline'

/** What the pipe is made of or wrapped in. */
export type PipeFinish = 'insulation' | 'copper' | 'steel' | 'galvanised'

export interface Pipe {
  id: string
  /** Corners of the route, in the direction the water flows. */
  route: readonly Point[]
  radius: number
  finish: PipeFinish
  /** Water temperature where the pipe starts and ends, in °C. It sets the colour of the flow. */
  temperature: readonly [from: number, to: number]
  /** Metres per second. */
  speed: number
  /** A cut-open piece that shows the water, in metres from the start of the pipe. */
  cutOpen?: readonly [from: number, to: number]
}

/** Inside of the room, in metres. The floor is at 0. */
export const ROOM = { left: -8, right: 8, back: -5, front: 5, height: 4.2 }

const { left, right, back, height } = ROOM

const DISTRICT: Pipe[] = [
  {
    id: 'district-supply',
    route: [
      [left, 2.5, -2.95],
      [-7.02, 2.5, -2.95],
      [-7.02, 0.55, -2.95],
      [-6.5, 0.55, -3.18],
    ],
    radius: 0.085,
    finish: 'insulation',
    temperature: [94, 94],
    speed: 0.9,
  },
  {
    id: 'district-return',
    route: [
      [-6.5, 1.38, -3.25],
      [-7.4, 1.38, -3.45],
      [-7.4, 2.05, -3.45],
      [left, 2.05, -3.45],
    ],
    radius: 0.085,
    finish: 'insulation',
    temperature: [39, 39],
    speed: 0.9,
  },
  {
    id: 'district-supply-hot-water',
    route: [
      [-7.02, 2.5, -2.95],
      [-7.02, 3.05, -2.95],
      [-3.05, 3.05, -2.95],
      [-3.05, 0.55, -2.95],
      [-2.66, 0.55, -3.2],
    ],
    radius: 0.05,
    finish: 'steel',
    temperature: [94, 93],
    speed: 0.7,
    cutOpen: [1.6, 2.8],
  },
  {
    id: 'district-return-hot-water',
    route: [
      [-2.66, 1.28, -3.3],
      [-2.95, 1.28, -3.45],
      [-2.95, 3.28, -3.45],
      [-7.62, 3.28, -3.45],
      [-7.62, 2.05, -3.45],
    ],
    radius: 0.05,
    finish: 'steel',
    temperature: [33, 33],
    speed: 0.7,
  },
]

const HEATING: Pipe[] = [
  {
    id: 'heating-exchanger-to-pump',
    route: [
      [-6.09, 1.38, -3.18],
      [-5.55, 1.38, -3.18],
      [-5.55, 0.75, -3.18],
      [-4.98, 0.75, -3.22],
    ],
    radius: 0.062,
    finish: 'copper',
    temperature: [55, 55],
    speed: 0.8,
  },
  {
    id: 'heating-main-supply',
    route: [
      [-4.85, 0.88, -3.25],
      [-4.85, 2.72, -3.25],
      [0.72, 2.72, -3.25],
      [0.72, 1.15, -3.25],
      [0.72, 1.15, -4.35],
      [1.1, 1.15, -4.35],
    ],
    radius: 0.062,
    finish: 'copper',
    temperature: [55, 54],
    speed: 0.8,
    cutOpen: [2.4, 3.6],
  },
  {
    id: 'heating-main-return',
    route: [
      [1.1, 0.7, -4],
      [0.45, 0.7, -4],
      [0.45, 2.42, -4],
      [-3.42, 2.42, -4],
      [-3.42, 0.5, -4],
      [-3.42, 0.5, -2.98],
      [-5.7, 0.5, -2.98],
      [-6.09, 0.55, -3.18],
    ],
    radius: 0.062,
    finish: 'copper',
    temperature: [38, 37],
    speed: 0.8,
  },
  {
    id: 'heating-refill',
    route: [
      [left, 1, -4.25],
      [-4.6, 1, -4.25],
      [-4.6, 0.3, -4.25],
      [-4.6, 0.3, -3.1],
      [-4.6, 0.5, -2.98],
    ],
    radius: 0.024,
    finish: 'copper',
    temperature: [9, 20],
    speed: 0.3,
  },
]

const CIRCUITS = [0, 1, 2, 3, 4, 5]

/** Six heating circuits: each leaves the supply header, serves a floor, and comes back. */
const HEATING_CIRCUITS: Pipe[] = CIRCUITS.flatMap((i): Pipe[] => {
  const x = 1.32 + i * 0.5
  const up = 2.45 + (i % 3) * 0.24
  return [
    {
      id: `heating-circuit-${String(i + 1)}-supply`,
      route: [
        [x, 1.15, -4.35],
        [x, up, -4.35],
        [x, up, -3.45],
        [x, height, -3.45],
      ],
      radius: 0.036,
      finish: 'copper',
      temperature: [54, 54],
      speed: 0.55 + (i % 4) * 0.12,
    },
    {
      id: `heating-circuit-${String(i + 1)}-return`,
      route: [
        [x + 0.22, height, -3.75],
        [x + 0.22, up - 0.3, -3.75],
        [x + 0.22, up - 0.3, -4],
        [x + 0.22, 0.7, -4],
      ],
      radius: 0.036,
      finish: 'copper',
      temperature: [40 - i, 38 - i],
      speed: 0.55 + (i % 4) * 0.12,
    },
  ]
})

const COOLING: Pipe[] = [
  {
    id: 'chiller-supply',
    route: [
      [right, 3, -4.3],
      [6.72, 3, -4.3],
      [6.72, 0.55, -4.3],
      [6.05, 0.55, -3.85],
    ],
    radius: 0.075,
    finish: 'insulation',
    temperature: [7, 7],
    speed: 0.8,
  },
  {
    id: 'chiller-return',
    route: [
      [6.05, 2.05, -3.7],
      [7.05, 2.05, -3.7],
      [7.05, 2.66, -3.7],
      [right, 2.66, -3.7],
    ],
    radius: 0.075,
    finish: 'insulation',
    temperature: [14, 14],
    speed: 0.8,
  },
  {
    id: 'cooling-pump-1-suction',
    route: [
      [5.45, 0.55, -3.2],
      [5.1, 0.55, -2.85],
      [5.1, 0.55, -2.3],
    ],
    radius: 0.065,
    finish: 'steel',
    temperature: [7, 7],
    speed: 0.9,
  },
  {
    id: 'cooling-pump-2-suction',
    route: [
      [5.75, 0.55, -3.2],
      [5.95, 0.55, -2.85],
      [5.95, 0.55, -2.3],
    ],
    radius: 0.065,
    finish: 'steel',
    temperature: [7, 7],
    speed: 0.9,
  },
  {
    id: 'cooling-pump-1-discharge',
    route: [
      [5.1, 0.7, -2.2],
      [5.1, 2.05, -2.2],
      [7.4, 2.05, -2.2],
      [7.4, 1.25, -2.2],
    ],
    radius: 0.065,
    finish: 'steel',
    temperature: [7, 7],
    speed: 0.9,
    cutOpen: [1.7, 2.8],
  },
  {
    id: 'cooling-pump-2-discharge',
    route: [
      [5.95, 0.7, -2.2],
      [5.95, 1.66, -2.2],
      [6.75, 1.66, -2.2],
      [6.75, 1.66, -1.72],
      [7.4, 1.66, -1.72],
      [7.4, 1.25, -1.72],
    ],
    radius: 0.065,
    finish: 'steel',
    temperature: [7, 7],
    speed: 0.9,
  },
  {
    id: 'cooling-main-return',
    route: [
      [7.1, 0.7, -2.3],
      [7.1, 0.7, -2.85],
      [6.4, 0.7, -2.85],
      [6.4, 1.7, -2.85],
      [6.05, 1.7, -3.35],
    ],
    radius: 0.065,
    finish: 'steel',
    temperature: [14, 14],
    speed: 0.9,
  },
]

/** Four cooling circuits along the right wall. */
const COOLING_CIRCUITS: Pipe[] = [0, 1, 2, 3].flatMap((i): Pipe[] => {
  const z = -1.25 + i * 0.7
  const up = i % 2 ? 2.7 : 3.05
  return [
    {
      id: `cooling-circuit-${String(i + 1)}-supply`,
      route: [
        [7.4, 1.25, z],
        [7.4, up, z],
        [right, up, z],
      ],
      radius: 0.04,
      finish: 'steel',
      temperature: [7, 7],
      speed: 0.6 + i * 0.08,
    },
    {
      id: `cooling-circuit-${String(i + 1)}-return`,
      route: [
        [right, up, z + 0.32],
        [7.1, up, z + 0.32],
        [7.1, 0.7, z + 0.32],
      ],
      radius: 0.04,
      finish: 'steel',
      temperature: [13 + i, 13 + i],
      speed: 0.6 + i * 0.08,
    },
  ]
})

const WATER: Pipe[] = [
  {
    id: 'cold-water-in',
    route: [
      [-1.86, 1.6, back],
      [-1.86, 1.6, -2.8],
      [-1.86, 0.55, -2.8],
      [-2.34, 0.55, -3.2],
    ],
    radius: 0.036,
    finish: 'copper',
    temperature: [8, 8],
    speed: 0.6,
  },
  {
    id: 'cold-water-west',
    route: [
      [-1.86, 1.6, -4.5],
      [-1.86, 3.55, -4.5],
      [-4.5, 3.55, -4.5],
      [-4.5, 3.55, back],
    ],
    radius: 0.03,
    finish: 'copper',
    temperature: [8, 9],
    speed: 0.5,
  },
  {
    id: 'cold-water-up',
    route: [
      [-1.6, 1.6, back],
      [-1.6, 1.6, -4.72],
      [-1.6, 2.85, -4.72],
      [-0.3, 2.85, -4.72],
      [-0.3, height, -4.72],
    ],
    radius: 0.03,
    finish: 'copper',
    temperature: [8, 9],
    speed: 0.5,
  },
  {
    id: 'hot-water-to-tank-1',
    route: [
      [-2.34, 1.28, -3.2],
      [-2.02, 1.28, -3.2],
      [-2.02, 2.28, -3.2],
      [-1.2, 2.28, -3.5],
      [-1.2, 2, -3.5],
    ],
    radius: 0.036,
    finish: 'copper',
    temperature: [58, 58],
    speed: 0.6,
  },
  {
    id: 'hot-water-tank-1-to-2',
    route: [
      [-0.85, 0.35, -3.25],
      [-0.65, 0.35, -2.95],
      [-0.65, 2.28, -2.95],
      [-0.1, 2.28, -3.5],
      [-0.1, 2, -3.5],
    ],
    radius: 0.036,
    finish: 'copper',
    temperature: [56, 56],
    speed: 0.6,
  },
  {
    id: 'hot-water-out',
    route: [
      [-0.1, 1.65, -3.1],
      [-0.1, 1.65, -2.7],
      [-0.1, 3.1, -2.7],
      [0.95, 3.1, -2.7],
      [0.95, 3.1, back],
    ],
    radius: 0.036,
    finish: 'copper',
    temperature: [57, 57],
    speed: 0.6,
  },
  {
    id: 'hot-water-circulation-return',
    route: [
      [0.2, 3.36, back],
      [0.2, 3.36, -2.5],
      [-1.2, 3.36, -2.5],
      [-1.2, 0.5, -2.5],
      [-1.2, 0.5, -3.1],
    ],
    radius: 0.03,
    finish: 'copper',
    temperature: [51, 50],
    speed: 0.4,
  },
  {
    id: 'hot-water-tank-refill',
    route: [
      [-1.86, 0.55, -2.8],
      [-1.86, 0.2, -2.8],
      [-0.1, 0.2, -2.8],
      [-0.1, 0.35, -3.1],
    ],
    radius: 0.024,
    finish: 'copper',
    temperature: [8, 12],
    speed: 0.3,
  },
]

const RACK: readonly {
  id: string
  radius: number
  finish: PipeFinish
  temperature: number
  reverse?: boolean
  cutOpen?: readonly [number, number]
}[] = [
  { id: 'rack-heating-supply', radius: 0.09, finish: 'insulation', temperature: 60 },
  { id: 'rack-heating-return', radius: 0.09, finish: 'insulation', temperature: 38, reverse: true },
  { id: 'rack-hot-water', radius: 0.05, finish: 'copper', temperature: 56, cutOpen: [6.2, 8.2] },
  { id: 'rack-cold-water', radius: 0.05, finish: 'copper', temperature: 9, cutOpen: [6.6, 8.6] },
  { id: 'rack-cooling-supply', radius: 0.08, finish: 'galvanised', temperature: 7 },
  { id: 'rack-cooling-return', radius: 0.08, finish: 'galvanised', temperature: 15, reverse: true },
  { id: 'rack-heat-recovery', radius: 0.06, finish: 'steel', temperature: 28, cutOpen: [7, 9] },
]

export const RACK_HEIGHT = 3.62

/** Mains that cross the whole room under the ceiling. */
const RACK_MAINS: Pipe[] = RACK.map((main, i) => {
  const z = -2 + i * 0.27
  const west: Point = [left, RACK_HEIGHT, z]
  const east: Point = [right, RACK_HEIGHT, z]
  return {
    id: main.id,
    route: main.reverse ? [east, west] : [west, east],
    radius: main.radius,
    finish: main.finish,
    temperature: [main.temperature, main.temperature],
    speed: 1,
    ...(main.cutOpen && { cutOpen: main.cutOpen }),
  }
})

/** Every pipe in the plant room with moving water: 50. */
export const PIPES: readonly Pipe[] = [
  ...DISTRICT,
  ...HEATING,
  ...HEATING_CIRCUITS,
  ...COOLING,
  ...COOLING_CIRCUITS,
  ...WATER,
  ...RACK_MAINS,
]

/** How tight the pipe bends, in metres. */
export const bendRadius = (pipe: Pipe): number => Math.max(0.1, pipe.radius * 2.4)

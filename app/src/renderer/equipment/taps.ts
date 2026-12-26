import { type BufferGeometry, LatheGeometry, Vector2 } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { addPipe, bendOf } from '../building/routes'
import { box, cylinder, Parts, pipe, type Point, roundedBox, torus } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { type Branch, type EquipmentModel, type Port, standInPlace, type Way } from './model'
import { ALONG_X, ALONG_Z } from './parts/shapes'
import { type BodyPart, type EquipmentType, sizesOf } from './type'

/** The size that all is drawn in here: that of the taps which the app has. Others are stretched. */
const [WIDTH, HEIGHT, DEPTH] = [1.2, 0.9, 0.5]
/** From the middle of one fixture to the next. The pipes come down between them. */
const APART = 0.43
/** The radius of the pipe to one tap, and of the water that falls from it. */
const [PIPE, JET] = [0.006, 0.008]
/** Where the pipes run along the wall, the cold ones before the hot ones. */
const AT_WALL = { cold: -0.2, hot: -0.228 }
/** How far each pipe is from the next one at the distributor, and how far that is below the ports. */
const [BESIDE, DISTRIBUTOR] = [0.045, 0.045]

type Side = keyof typeof AT_WALL
type Kind = 'sink' | 'basin' | 'toilet'

/** Something that water runs into, and where its pipes end. */
interface Fixture {
  /** Above the wall pipes, on both sides of its middle: where each pipe ends. */
  readonly inlet: Readonly<Record<Side, readonly [aside: number, height: number]>>
  /** The way of the water through the tap and the air, down to where it lands. */
  readonly through: readonly Point[]
  readonly falls: readonly Point[]
}

/** Whether it is a place with taps, and nothing else. */
export const isTaps = ({ body }: EquipmentType): boolean =>
  body.length > 0 && body.length <= 3 && body.every(({ type }) => type === 'tap')

/** What the taps of this part of the body fill. */
function kindOf({ id, paths }: BodyPart): Kind {
  if (Object.keys(paths).length === 1) return 'toilet'
  return id.includes('kitchen') ? 'sink' : 'basin'
}

/**
 * The taps of one place, with a sink, a basin and a toilet for those that it has. One stands for
 * all of its kind. The pipes come from above, and each tap has a pipe of its own from there.
 */
export function createTaps(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const { size } = type.look
  const still = new Parts()
  const inlets = type.connections.filter(({ medium }) => medium === 'water')
  const portX = (index: number) => ((index + 0.5) / inlets.length - 0.5) * WIDTH * 0.8
  const ports = Object.fromEntries(
    inlets.map(({ id }, i): [string, Port] => {
      const x = portX(i)
      still.add('brass', cylinder(0.017, 0.02, 6), [x, HEIGHT - 0.01, 0])
      const depth = BESIDE * (type.body.length - 1) + 0.036
      still.add('brass', roundedBox(0.026, 0.028, depth, 0.006), [x, HEIGHT - 0.03, 0])
      return [id, { at: [x, HEIGHT, 0], towards: [0, 1, 0] }]
    }),
  )

  const ways: Record<string, Way> = {}
  const taps = type.body.flatMap((part, i) => {
    const sizes = sizesOf(part, equipment)
    const count = sizes['number'] ?? 1
    // Nothing is drawn that the building does not have.
    if (count < 1) return []
    const kind = kindOf(part)
    const slot = type.body.length === 1 ? 0 : i - (type.body.length - 1) / 2
    const x = slot * APART * (type.body.length === 2 ? 1.4 : 1)
    const fixture = ADD[kind](still, x)
    const paths = Object.entries(part.paths)
    for (const [path, ends] of paths) {
      const from = inlets.findIndex(({ id }) => id === ends?.from)
      if (from < 0) continue
      const side: Side = path.includes('hot') ? 'hot' : 'cold'
      const start = portX(from)
      const row = (i - (type.body.length - 1) / 2) * -BESIDE
      const [aside, up] = fixture.inlet[side]
      const [wall, low] = [AT_WALL[side], levelOf(side, i)]
      const route: Point[] = [
        [start, HEIGHT - DISTRIBUTOR, row],
        [start, low, row],
        [start, low, wall],
        [x + aside, low, wall],
        [x + aside, up, wall],
      ]
      addPipe(still, route, PIPE)
      still.add('brass', cylinder(PIPE * 1.7, 0.016, 6), [x + aside, up - 0.008, wall])
      const branch = { radius: PIPE, done: [0, 1], beside: 1 } as const
      const branches: Branch[] = [{ ...branch, route }]
      // Both waters fall as one, which is drawn with the first of them.
      if (path === paths[0]?.[0]) {
        const falls = [...fixture.through, ...fixture.falls].slice(-2)
        const mixedWith = paths.slice(1).map(([other]) => `${equipment.id}/${part.id}/${other}`)
        const jet = { route: falls, radius: JET, done: [1, 1], beside: 1, falls: true } as const
        branches.push({ ...jet, mixedWith })
      }
      const way = { medium: 'water', route, radius: PIPE, bend: bendOf(PIPE) } as const
      ways[`${part.id}/${path}`] = { ...way, isOpen: false, branches }
    }
    const { flow: nominal = 0.1, pressure: tested = 300, 'hot-share': hot = 0 } = sizes
    const handle = type.actuators.find(({ moves }) => moves.includes(part.id))?.id
    // How much of each water one open tap lets through, in l/s
    const each = { cold: nominal * (1 - hot / 100), hot: nominal * (hot / 100) }
    return [{ part, count, each, tested, handle, running: 0 }]
  })

  const object = still.build(materials)
  object.scale.set(size.width_m / WIDTH, size.height_m / HEIGHT, size.depth_m / DEPTH)
  const model = standInPlace(equipment, type, object, [], ports, ways)
  const { id, name } = equipment
  return {
    ...model,
    update: (readings, seconds) => {
      model.update(readings, seconds)
      const pressure = readings.number(`${id}/pressure`)
      for (const tap of taps) {
        const { part, count, each, tested, handle } = tap
        const flowOf = (side: Side) => Math.max(0, readings.flow?.(`${id}/${part.id}/${side}`) ?? 0)
        const [cold, hot] = [flowOf('cold'), flowOf('hot')]
        const isHeld = handle !== undefined && readings.isOn(`${id}/${handle}`)
        // Either water tells how many are open, because the other one can be shut. Each tap lets
        // through more at a higher pressure, which is only known where cold water comes.
        const isColdShut = hot > 0 && cold < each.cold * 0.1
        const open = isColdShut
          ? hot / each.hot
          : cold / (each.cold * Math.sqrt(Math.max(pressure ?? tested, 1) / tested))
        if (cold + hot === 0) tap.running = 0
        else tap.running = isHeld ? count : Math.min(count, Math.max(1, Math.round(open)))
      }
    },
    describe: () => {
      const seen = taps.map(({ part, count, running }) => {
        const what = part.id.replaceAll('-', ' ')
        if (running === 0) return `${what} not running`
        return count === 1
          ? `${what} running`
          : `${what} running at ${String(running)} of ${String(count)}`
      })
      return [name, seen.join(', ')].filter(Boolean).join(': ')
    },
  }
}

/** How high the pipe to each fixture runs, so that no pipe goes through another. */
const levelOf = (side: Side, index: number): number =>
  side === 'cold' ? ([0.6, 0.5, 0.3][index] ?? 0.5) : ([0.4, 0.45, 0.55][index] ?? 0.45)

/** A bowl that is open above, with its rim at y = 0. `long` stretches it to the front. */
function bowl(radius: number, deep: number, wall: number, long = 1): BufferGeometry {
  const steps = 10
  const curve = (r: number, down: number) =>
    Array.from({ length: steps + 1 }, (_, i) => {
      const angle = (i / steps) * (Math.PI / 2)
      return new Vector2(Math.sin(angle) * r, -Math.cos(angle) * down)
    })
  const [outside, inside] = [curve(radius, deep), curve(radius - wall, deep - wall)]
  return new LatheGeometry([...outside, ...inside.toReversed()], 40).scale(1, 1, long)
}

/** Draws each kind of fixture at `x`, and tells where its water comes in and goes. */
const ADD: Record<Kind, (parts: Parts, x: number) => Fixture> = {
  sink: addSink,
  basin: addBasin,
  toilet: addToilet,
}

/** A tap with one spout and a handle on each side: hot is left, and cold is right. */
function addMixer(parts: Parts, at: Point, rise: number, reach: number): Point {
  const [x, y, z] = at
  const spout: Point[] = [
    [x, y, z],
    [x, y + rise, z],
    [x, y + rise, z + reach],
    [x, y + rise * 0.72, z + reach],
  ]
  parts.add('steel', cylinder(0.018, 0.02, 24), [x, y + 0.01, z])
  parts.add('steel', cylinder(0.011, 0.085, 20), [x, y + 0.03, z], ALONG_X)
  parts.add('steel', pipe(spout, 0.009, Math.min(rise, reach) * 0.45, 16))
  for (const [side, colour] of [
    [-1, 'red'],
    [1, 'blue'],
  ] as const) {
    parts.add('steel', cylinder(0.014, 0.022, 20), [x + side * 0.046, y + 0.03, z], ALONG_X)
    parts.add(colour, cylinder(0.009, 0.003, 20), [x + side * 0.0585, y + 0.03, z], ALONG_X)
  }
  return [x, y + rise * 0.72, z + reach]
}

/** The bent white pipe below a sink, to where the water leaves in the wall. */
function addTrap(parts: Parts, x: number, y: number, z: number): void {
  const [low, back] = [y - 0.13, -DEPTH / 2]
  const route: Point[] = [
    [x, y, z],
    [x, low, z],
    [x, low, z - 0.07],
    [x, low + 0.06, z - 0.07],
    [x, low + 0.06, back],
  ]
  parts.add('white', pipe(route, 0.017, 0.03, 16))
  parts.add('white', cylinder(0.026, 0.014, 24), [x, low + 0.06, back + 0.02], ALONG_Z)
}

function addSink(parts: Parts, x: number): Fixture {
  const [w, thick, top] = [0.33, 0.03, HEIGHT]
  const [front, back] = [DEPTH / 2, -DEPTH / 2]
  // The cupboard has no doors, so that the pipes in it can be seen.
  parts.add('white', box(0.016, top - thick, DEPTH), [x - w / 2 + 0.008, (top - thick) / 2, 0])
  parts.add('white', box(w - 0.016, 0.016, DEPTH), [x + 0.008, 0.09, 0])
  parts.add('dark', box(w - 0.03, 0.08, 0.016), [x + 0.008, 0.041, front - 0.05])
  parts.add('steel', cylinder(0.012, top - thick, 16), [
    x + w / 2 - 0.02,
    (top - thick) / 2,
    front - 0.03,
  ])
  // The worktop around the sink
  const [hole, near, far] = [0.24, 0.19, -0.13]
  const y = top - thick / 2
  const side = (w - hole) / 2
  for (const s of [-1, 1]) {
    parts.add('oak', box(side, thick, DEPTH), [x + s * (hole + side) * 0.5, y, 0])
  }
  parts.add('oak', box(hole, thick, front - near), [x, y, (front + near) / 2])
  parts.add('oak', box(hole, thick, far - back), [x, y, (far + back) / 2])
  // The sink of steel: its walls, its floor and its drain
  const [deep, wall, long] = [0.17, 0.004, near - far]
  const middle = (near + far) / 2
  for (const s of [-1, 1]) {
    parts.add('steel', box(wall, deep, long), [x + (s * hole) / 2, top - deep / 2, middle])
    parts.add('steel', box(hole, deep, wall), [x, top - deep / 2, middle + (s * long) / 2])
  }
  parts.add('steel', box(hole, wall, long), [x, top - deep, middle])
  parts.add('dark', cylinder(0.022, 0.003, 24), [x, top - deep + 0.0035, middle])
  addTrap(parts, x, top - deep, middle)
  const spout = addMixer(parts, [x, top, -0.19], 0.24, 0.2)
  const inlet = { cold: [0.03, top], hot: [-0.03, top] } as const
  return { inlet, through: [spout], falls: [[spout[0], top - deep + 0.005, spout[2]]] }
}

function addBasin(parts: Parts, x: number): Fixture {
  const [radius, deep, top] = [0.18, 0.14, 0.86]
  const middle = 0.02
  parts.add('white', bowl(radius, deep, 0.014, 1.12), [x, top, middle])
  parts.add(
    'white',
    torus(radius - 0.007, 0.007)
      .rotateX(Math.PI / 2)
      .scale(1, 1, 1.12),
    [x, top, middle],
  )
  // The shelf at the back carries the tap, and the whole hangs on the wall.
  parts.add('white', roundedBox(0.3, 0.05, 0.11, 0.012), [x, top - 0.02, -0.195])
  parts.add('steel', cylinder(0.02, 0.003, 24), [x, top - deep + 0.0155, middle])
  addTrap(parts, x, top - deep, middle)
  const spout = addMixer(parts, [x, top + 0.005, -0.205], 0.12, 0.14)
  const inlet = { cold: [0.03, top - 0.045], hot: [-0.03, top - 0.045] } as const
  const depth = deep * Math.sqrt(1 - ((spout[2] - middle) / (radius * 1.12)) ** 2)
  return { inlet, through: [spout], falls: [[spout[0], top - depth + 0.016, spout[2]]] }
}

function addToilet(parts: Parts, x: number): Fixture {
  const [rim, middle] = [0.42, 0.07]
  parts.add('white', bowl(0.15, 0.24, 0.02, 1.16), [x, rim, middle])
  parts.add('white', cylinder(0.12, 0.26, 36, 0.085).scale(1, 1, 1.3), [x, 0.13, middle - 0.03])
  // The seat, and the lid that is up
  parts.add(
    'white',
    torus(0.128, 0.018)
      .rotateX(Math.PI / 2)
      .scale(1, 0.6, 1.16),
    [x, rim + 0.01, middle],
  )
  // The tank has no front, so that it can be seen when it fills.
  const [w, low, high, back, deep] = [0.29, 0.46, 0.82, -0.18, 0.13]
  parts.add('white', box(w, high - low, 0.012), [x, (low + high) / 2, back - deep / 2 + 0.006])
  for (const s of [-1, 1]) {
    parts.add('white', box(0.012, high - low, deep), [
      x + (s * (w - 0.012)) / 2,
      (low + high) / 2,
      back,
    ])
  }
  parts.add('acrylic', box(w - 0.024, high - low, 0.004), [x, (low + high) / 2, back + deep / 2])
  parts.add('white', roundedBox(w + 0.012, 0.022, deep + 0.012, 0.006), [x, high + 0.011, back])
  parts.add('white', roundedBox(w + 0.012, 0.022, deep + 0.012, 0.006), [x, low - 0.011, back])
  parts.add('steel', cylinder(0.022, 0.01, 24), [x, high + 0.027, back])
  // The pipe that the flush goes through, and the pipe out through the wall
  parts.add('white', cylinder(0.026, high - low - 0.12, 24), [x, (low + high) / 2 - 0.05, back])
  parts.add('white', cylinder(0.045, 0.16, 28), [x, 0.18, -DEPTH / 2 + 0.08], ALONG_Z)
  // The valve that fills it, with its float
  const at: Point = [x + 0.1, high - 0.05, AT_WALL.cold]
  parts.add('brass', cylinder(0.012, 0.03, 20), at)
  parts.add('brass', cylinder(0.003, 0.1, 10), [at[0] - 0.05, at[1], at[2] + 0.02], ALONG_X)
  parts.add('black', roundedBox(0.04, 0.05, 0.04, 0.01), [at[0] - 0.11, at[1] - 0.02, back])
  const out: Point = [at[0] - 0.02, at[1] - 0.012, at[2] + 0.02]
  const inlet = { cold: [0.1, at[1]], hot: [0.06, at[1]] } as const
  return { inlet, through: [out], falls: [[out[0], low + 0.01, out[2]]] }
}

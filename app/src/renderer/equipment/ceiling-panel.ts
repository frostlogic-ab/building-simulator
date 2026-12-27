import { Group } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { addPipe, bendOf } from '../building/routes'
import { Parts, type Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import {
  type Branch,
  type EquipmentModel,
  type PlacedPart,
  type Port,
  standInPlace,
  type Way,
} from './model'
import { partNamed } from './parts'
import { HEADER, PIPES_UP, pipesAcross } from './parts/ceiling-panel'
import { type EquipmentType, sizesOf } from './type'

/** The pipe to and from it, and the water in a pipe on the plate, in metres. */
const [PIPE, WATER] = [0.0065, 0.011]
/** How high above the underside its pipes end. The connection goes on from there. */
const PORT = 0.17
/** How far from the middle its ports are, as a part of its length. The core puts them there too. */
const PORTS = 0.4

/** What hangs from the ceiling with pipes on top: a plate that warms, or a beam that cools. */
const HANGS = ['ceiling-panel', 'chilled-beam'] as const

/** Whether water warms a plate under the ceiling or cools a beam there, and nothing else. */
export const isCeilingPanel = ({ look: { shapes }, body }: EquipmentType): boolean =>
  shapes.some(
    ({ shape, part }) => HANGS.some((it) => it === shape) && body.some(({ id }) => id === part),
  )

/**
 * A plate or a beam that hangs from the ceiling, with its valve on top at the left. The water comes down to the
 * valve, spreads over the pipes on the plate, and leaves on the right.
 */
export function createCeilingPanel(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const { width_m: length, height_m: height, depth_m: width } = type.look.size
  const object = new Group()
  const make = (name: string) => {
    const shape = type.look.shapes.find((it) => it.shape === name)
    const body = type.body.find(({ id }) => id === shape?.part)
    if (!shape || !body) return undefined
    const room = { length, height, width }
    const request = { sizes: sizesOf(body, equipment), room, flow: 1, byHand: false, doors: [] }
    return { body, shape, made: partNamed(name)({ ...request, flow: 1 }, materials) }
  }
  const beam = make('chilled-beam')
  const panel = make('ceiling-panel') ?? beam
  if (!panel) throw new Error('A ceiling panel needs its plate')
  panel.made.object.position.y = panel.made.extent.height / 2
  const placed: PlacedPart[] = [{ ...panel.shape, made: panel.made }]

  const still = new Parts()
  const ports: Record<string, Port> = {}
  const ways: Record<string, Way> = {}
  const pathOf = ({ paths }: EquipmentType['body'][number]) =>
    Object.entries(paths).find(([path]) => path === 'water')
  const way = (id: string, branches: Branch[], under?: Pick<Way, 'radiates' | 'cools'>) => {
    const whole = { medium: 'water', radius: PIPE, bend: bendOf(PIPE), isOpen: false } as const
    const route = branches.flatMap((it) => it.route)
    ways[id] = { ...whole, route, branches, ...under }
  }
  const line = (route: Point[], done: Branch['done'], radius = PIPE, beside = 1): Branch => ({
    route,
    radius,
    done,
    beside,
  })

  const [left, right] = [-PORTS * length, PORTS * length]
  const end = panel.made.extent.length / 2 - HEADER
  const come: Point = [left, PORT, 0]
  const valve = make('radiator-valve')
  let supply: Point[] = [come, [left, PIPES_UP, 0], [-end, PIPES_UP, 0]]
  const [first, passed] = valve ? (pathOf(valve.body) ?? []) : []
  if (valve) {
    const { inlet = [0, 0, 0], outlet = [0, 0, 0] } = valve.made.ports
    // Upside down, so that the water comes from above and goes on to the left.
    const { object: turned } = valve.made
    turned.rotation.z = Math.PI
    turned.position.set(left, PIPES_UP + outlet[1], 0)
    placed.push({ ...valve.shape, made: valve.made })
    const into: Point = [left, turned.position.y - inlet[1], 0]
    addPipe(still, [come, into], PIPE)
    way(`${valve.body.id}/${String(first)}`, [line([come, into], [0, 0])])
    supply = [
      [left - outlet[0], PIPES_UP, 0],
      [-end, PIPES_UP, 0],
    ]
  }
  addPipe(still, supply, PIPE)
  const back: Point[] = [
    [end, PIPES_UP, 0],
    [right, PIPES_UP, 0],
    [right, PORT, 0],
  ]
  addPipe(still, back, PIPE)
  for (const { made } of placed) object.add(made.object)

  const across = pipesAcross(panel.made.extent.width)
  // From the middle of the pipe at an end to the first or the last of the others.
  const header = (x: number, done: Branch['done'], isOut: boolean): Branch[] =>
    [across[0] ?? 0, across.at(-1) ?? 0].map((z) => {
      const route: Point[] = [
        [x, PIPES_UP, 0],
        [x, PIPES_UP, z],
      ]
      return line(isOut ? route.toReversed() : route, done, WATER, 2)
    })
  const along = across.map((z) =>
    line(
      [
        [-end, PIPES_UP, z],
        [end, PIPES_UP, z],
      ],
      [0, 1],
      WATER,
      across.length,
    ),
  )
  const [path, passes] = pathOf(panel.body) ?? []
  const half = panel.made.extent.length / 2
  way(
    `${panel.body.id}/${String(path)}`,
    [
      line(supply, [0, 0]),
      ...header(-end, [0, 0], false),
      ...along,
      ...header(end, [1, 1], true),
      line(back, [1, 1]),
    ],
    { [beam ? 'cools' : 'radiates']: { from: [-half, 0, 0], to: [half, 0, 0] } },
  )
  // The supply air of the room comes in at the end of a beam.
  const air = type.connections.find(({ medium }) => medium === 'air')
  if (air) ports[air.id] = { at: [-half, height / 2, 0], towards: [-1, 0, 0] }

  const up: Point = [0, 1, 0]
  const from = (passed ?? passes)?.from
  if (from !== undefined) ports[from] = { at: come, towards: up }
  if (passes) ports[passes.to] = { at: [right, PORT, 0], towards: up }
  object.add(still.build(materials))
  return standInPlace(equipment, type, object, placed, ports, ways)
}

import { Group } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { addPipe, bendOf } from '../building/routes'
import { box, Parts, type Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { type Branch, type EquipmentModel, type PlacedPart, standInPlace, type Way } from './model'
import { partNamed } from './parts'
import { channelsOf, EDGE, WATER_IN_PANEL } from './parts/radiator'
import { type EquipmentType, sizesOf } from './type'

/** The pipes to and from it, and a channel in its panels, in metres. */
const [PIPE, CHANNEL] = [0.0065, 0.006]
/** From its side to the pipe that goes down there. */
const BESIDE = 0.036

/** Whether water warms a panel in a room, and nothing else. */
export const isRadiator = ({ look: { shapes }, body }: EquipmentType): boolean =>
  shapes.some(({ shape, part }) => shape === 'radiator' && body.some(({ id }) => id === part))

/**
 * A radiator on a wall, with its valve on the left. The water comes up to the valve, spreads along
 * the top, sinks through the channels of the panels and leaves at the bottom on the right.
 */
export function createRadiator(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const { width_m: width, height_m: height, depth_m: depth } = type.look.size
  const object = new Group()
  const make = (name: string) => {
    const shape = type.look.shapes.find((it) => it.shape === name)
    const body = type.body.find(({ id }) => id === shape?.part)
    if (!shape || !body) return undefined
    const room = { length: width - 0.2, height: height - 0.1, width: depth }
    const request = { sizes: sizesOf(body, equipment), room, flow: 1, byHand: false, doors: [] }
    return { body, shape, made: partNamed(name)({ ...request, flow: 1 }, materials) }
  }
  const panel = make('radiator')
  if (!panel) throw new Error('A radiator needs its panel')
  const { extent } = panel.made
  const [half, up] = [extent.length / 2, height - extent.height / 2]
  panel.made.object.position.y = up
  const placed: PlacedPart[] = [{ ...panel.shape, made: panel.made }]
  const [high, low] = [height - EDGE, height - extent.height + EDGE]

  const still = new Parts()
  // What holds it on the wall
  for (const side of [-0.6, 0.6]) {
    const bracket = box(0.03, extent.height * 0.8, 0.012)
    still.add('casing', bracket, [side * half, up, -depth / 2 + 0.006])
    still.add('casing', box(0.012, 0.02, depth / 2), [side * half, up + 0.1, -depth / 4])
  }

  const left = -half - BESIDE
  const right = half + BESIDE - 0.01
  const ports = {} as Record<string, { at: Point; towards: Point }>
  const ways: Record<string, Way> = {}
  const way = (id: string, branches: Branch[], warms?: Way['warms']) => {
    const route = branches.flatMap((it) => it.route)
    const whole = {
      medium: 'water',
      route,
      radius: PIPE,
      bend: bendOf(PIPE),
      isOpen: false,
    } as const
    ways[id] = { ...whole, branches, ...(warms && { warms }) }
  }
  const pathOf = (body: EquipmentType['body'][number]) => Object.entries(body.paths)[0]
  const line = (route: Point[], done: readonly [number, number]): Branch => ({
    route,
    radius: PIPE,
    done,
    beside: 1,
  })

  const valve = make('radiator-valve')
  const [inlet = [0, 0, 0], outlet = [0, 0, 0]] = [
    valve?.made.ports['inlet'],
    valve?.made.ports['outlet'],
  ]
  const at: Point = [left, high - outlet[1], 0]
  const [first, passed] = valve ? (pathOf(valve.body) ?? []) : []
  if (valve) {
    valve.made.object.position.set(...at)
    placed.push({ ...valve.shape, made: valve.made })
  }
  for (const { made } of placed) object.add(made.object)
  const under: Point = [left, valve ? at[1] + inlet[1] : high, 0]
  addPipe(still, [[left, 0, 0], under], PIPE)
  const [path, passes] = pathOf(panel.body) ?? []
  const supply = [[left, 0, 0], under] as Point[]
  if (valve) {
    way(`${valve.body.id}/${String(first)}`, [line(supply, [0, 0])])
  }

  // In the panels
  const channels = channelsOf(extent.length)
  const [start, end] = [channels[0] ?? 0, channels.at(-1) ?? 0]
  const branches = [-WATER_IN_PANEL, WATER_IN_PANEL].flatMap((z): Branch[] => [
    {
      route: [
        [start, high, z],
        [end, high, z],
      ],
      radius: CHANNEL,
      done: [0, 0],
      beside: 2,
    },
    ...channels.map((x): Branch => ({
      route: [
        [x, high, z],
        [x, low, z],
      ],
      radius: CHANNEL,
      done: [0, 1],
      beside: 2 * channels.length,
    })),
    {
      route: [
        [start, low, z],
        [end, low, z],
      ],
      radius: CHANNEL,
      done: [1, 1],
      beside: 2,
    },
  ])
  const back: Point[] = [
    [half - 0.01, low, 0],
    [right, low, 0],
    [right, 0, 0],
  ]
  addPipe(still, back, PIPE)
  const top: Point = [half, height, 0]
  way(
    `${panel.body.id}/${String(path)}`,
    [...(valve ? [] : [line(supply, [0, 0])]), ...branches, line(back, [1, 1])],
    { from: [-half, height, 0], to: top, towards: [0, 0, 1] },
  )

  const down: Point = [0, -1, 0]
  const from = (passed ?? passes)?.from
  if (from !== undefined) ports[from] = { at: [left, 0, 0], towards: down }
  if (passes) ports[passes.to] = { at: [right, 0, 0], towards: down }
  object.add(still.build(materials))
  return standInPlace(equipment, type, object, placed, ports, ways)
}

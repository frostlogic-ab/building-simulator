import { Group } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { addPipe, bendOf, tidyRoute } from '../building/routes'
import { cylinder, Parts, type Point, sphere } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { addPorts, type JoinedPart, placeParts } from './assembled'
import { type Branch, type EquipmentModel, type Port, standInPlace, type Way } from './model'
import { valveDiameter } from './parts/valve'
import { type BodyPart, type EquipmentType, sizesOf } from './type'

/** From the lower of two parts that a pipe joins from below to that pipe, in metres. */
const BELOW = 0.17
/** From a part that a pipe leaves sideways to where the pipe goes up, and from there to the side. */
const [ASIDE, FROM_SIDE] = [0.17, 0.1]
/** A pipe for something that need not be there ends after this length, with a cap. */
const STUB = 0.16

/** Where a pipe joins a part, and which way it leaves the part. */
interface Joint {
  port: Port
  /** Which way through the body it is an end of, such as `heat-exchanger/primary`. */
  way: string
  /** Whether the water normally comes out of the part here. */
  isOut: boolean
  /** Whether the water has nowhere to go behind it, as in an expansion vessel. */
  isDeadEnd: boolean
}

/** Whether pipes join its parts on a frame of its own, as in a substation. */
export const isPiped = ({ look, body }: EquipmentType): boolean =>
  look.shapes.some(({ shape }) => shape === 'frame') && body.length > 0

/**
 * Equipment with parts on a frame and pipes between them. The pipes follow from `body` in the
 * equipment.json: parts with the same place at the ends of their paths are joined there. Pipes from
 * outside join it on top.
 */
export function createPiped(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const { width_m: width, height_m: height } = type.look.size
  const object = new Group()
  const placed = placeParts(equipment, type, materials, object, true)
  const still = new Parts()
  const radius = Math.max(0.009, ...type.body.map((part) => radiusOf(part, equipment)))
  const bend = bendOf(radius)

  const ports: Record<string, Port> = {}
  const branches = new Map<string, Branch[]>()
  const lay = (way: string, route: readonly Point[], done: number) => {
    const line = tidyRoute(route)
    addPipe(still, line, radius)
    const all = branches.get(way) ?? []
    branches.set(way, [...all, { route: line, radius, done: [done, done], beside: 1 }])
  }

  const joints = new Map<string, Joint[]>()
  for (const part of type.body) {
    const shown = placed.find((it) => it.part === part.id && Object.keys(it.joints).length > 0)
    if (!shown) continue
    for (const [path, ends] of Object.entries(part.paths)) {
      if (!ends) continue
      const way = `${part.id}/${path}`
      const [start, end] = [jointOf(shown, path, 'in'), jointOf(shown, path, 'out')]
      const isDeadEnd = !start || !end
      const at = (place: string, port: Port | undefined, isOut: boolean) => {
        if (!port) return
        joints.set(place, [...(joints.get(place) ?? []), { port, way, isOut, isDeadEnd }])
      }
      const only = shown.joints[path]
      at(ends.from, start ?? (only && { at: only, towards: [0, -1, 0] }), false)
      at(ends.to, end, true)
      if (!start || !end) continue
      const through = throughPart(shown, start.at, end.at)
      branches.set(way, [{ route: through, radius, done: [0, 1], beside: 1 }])
    }
  }

  const top = (x: number): Port => ({ at: [x, height, 0], towards: [0, 1, 0] })
  for (const [place, all] of joints) {
    const joined = all.filter(({ isDeadEnd }) => !isDeadEnd)
    const source = joined.find(({ isOut }) => isOut) ?? joined[0]
    if (!source) continue
    const others = joined.filter((it) => it !== source)
    const connection = type.connections.find(({ id }) => id === place)
    let main: Point[] = []
    if (others.length === 0 && connection) {
      const { at, towards } = source.port
      const side = at[0] < 0 ? -1 : 1
      const x =
        towards[1] > 0.5
          ? at[0]
          : towards[1] < -0.5
            ? side * (width / 2 - FROM_SIDE)
            : at[0] + towards[0] * ASIDE
      const port = top(x)
      ports[place] = port
      still.add('brass', cylinder(radius * 1.7, 0.024, 6), [x, height - 0.012, 0])
      main = between(source.port, { at: port.at, towards: [0, -1, 0] })
      lay(source.way, source.isOut ? main : main.toReversed(), source.isOut ? 1 : 0)
    }
    for (const other of others) {
      main = between(source.port, other.port)
      lay(source.way, source.isOut ? main : main.toReversed(), source.isOut ? 1 : 0)
    }
    if (others.length > 0 && connection) {
      const [from, to] = longestLevel(main)
      const at: Point = [(from[0] + to[0]) / 2, from[1], (from[2] + to[2]) / 2]
      const end: Point = [at[0], at[1] + STUB, at[2]]
      ports[place] = { at: end, towards: [0, 1, 0] }
      addPipe(still, [at, end], radius)
      still.add('brass', cylinder(radius * 1.5, 0.026, 6), end)
    }
    for (const { port, way } of all.filter(({ isDeadEnd }) => isDeadEnd)) {
      const [x, y, z] = port.at
      const [from, to] = longestLevel(main)
      const on = Math.min(Math.max(x, Math.min(from[0], to[0])), Math.max(from[0], to[0]))
      const route: Point[] = [
        [on, from[1], from[2]],
        [on, y - 0.025, from[2]],
        [x, y - 0.025, z],
        port.at,
      ]
      lay(way, route, 0)
    }
    for (const at of main.slice(1, -1)) still.add('cutCopper', sphere(radius, 12), at)
  }

  const missing = type.connections.filter(({ id }) => !(id in ports))
  Object.assign(ports, addPorts({ connections: missing, look: type.look }, still))
  object.add(still.build(materials))
  const ways = Object.fromEntries(
    [...branches].map(([id, all]): [string, Way] => [
      id,
      {
        medium: 'water',
        route: all[0]?.route ?? [],
        radius,
        bend,
        isOpen: false,
        branches: all,
      },
    ]),
  )
  return standInPlace(equipment, type, object, placed, ports, ways)
}

function radiusOf(part: BodyPart, equipment: Equipment): number {
  const { kvs, 'water-flow': flow } = sizesOf(part, equipment)
  if (kvs !== undefined) return valveDiameter(kvs) / 2
  // Assumption: 0.5 l/s fits a pipe of 25 mm, as for the pump.
  return flow === undefined ? 0 : 0.0125 * (flow / 0.5) ** 0.4
}

function jointOf({ joints }: JoinedPart, path: string, end: 'in' | 'out'): Port | undefined {
  const at = joints[`${path}-${end}`] ?? joints[end === 'in' ? 'inlet' : 'outlet']
  if (!at) return undefined
  const all = Object.values(joints).filter((it) => it !== undefined)
  const middleOf = (axis: 0 | 1) => all.reduce((sum, it) => sum + it[axis], 0) / all.length
  const [across, up] = [at[0] - middleOf(0), at[1] - middleOf(1)]
  // Pipes leave an exchanger sideways, and go up and down through a valve.
  return Math.abs(across) > 1e-3
    ? { at, towards: [Math.sign(across), 0, 0] }
    : { at, towards: [0, Math.sign(up), 0] }
}

/** The way through the middle of a part, where nobody sees it, and not past its outside. */
function throughPart({ joints }: JoinedPart, from: Point, to: Point): Point[] {
  const all = Object.values(joints).filter((it) => it !== undefined)
  const middle = all.reduce((sum, [x]) => sum + x, 0) / all.length
  // Two ways through the same part pass on both sides of its middle.
  const x = middle + (from[0] - middle) * 0.3
  return tidyRoute([from, [x, from[1], from[2]], [x, to[1], to[2]], to])
}

const isUpright = ({ towards }: Port) => Math.abs(towards[1]) > 0.5

/** A pipe along the axes from one place to another, which leaves both the way that they look. */
function between(a: Port, b: Port): Point[] {
  const level = (y: number): Point[] => [a.at, [a.at[0], y, a.at[2]], [b.at[0], y, b.at[2]], b.at]
  if (isUpright(a) && isUpright(b)) {
    if (a.towards[1] !== b.towards[1]) return level((a.at[1] + b.at[1]) / 2)
    return a.towards[1] < 0
      ? level(Math.min(a.at[1], b.at[1]) - BELOW)
      : level(Math.max(a.at[1], b.at[1]) + BELOW)
  }
  if (isUpright(a)) return level(b.at[1])
  if (isUpright(b)) return level(a.at[1])
  const x = (a.at[0] + b.at[0]) / 2
  return [a.at, [x, a.at[1], a.at[2]], [x, b.at[1], b.at[2]], b.at]
}

/** The two ends of the longest level piece of a pipe. */
function longestLevel(route: readonly Point[]): readonly [Point, Point] {
  const nowhere: Point = [0, 0, 0]
  const pieces = route.slice(1).map((to, i) => [route[i] ?? to, to] as const)
  const long = ([a, b]: readonly [Point, Point]) =>
    Math.abs(a[1] - b[1]) < 1e-3 ? Math.abs(a[0] - b[0]) : 0
  return pieces.toSorted((a, b) => long(b) - long(a))[0] ?? [nowhere, nowhere]
}

import { Group } from 'three/webgpu'
import type { Connection, End, Model, Room } from '../../shared/api'
import {
  box,
  cylinder,
  Parts,
  pipe,
  type Point,
  roundCorners,
  roundedBox,
  torus,
} from '../scene/geometry'
import type { Materials } from '../scene/materials'
import type { EquipmentModel, Port, Way } from './model'
import { ring } from './parts/shapes'

/** How far from the unit a duct turns: the first one, and one that has to go around it. */
const [NEAR, FAR] = [0.42, 0.92]
/** How far an inlet from outdoors is from the unit, and how high air is blown out above its floor. */
const [INTAKE, EXHAUST] = [1.05, 3.55]
/** From the top of a unit to the pipes above it. */
const PIPES_ABOVE = [0.28, 0.36] as const

/** How far from the middle a pipe bends, in metres, and a duct, in radii. */
const [PIPE_BEND, DUCT_BEND] = [0.05, 1.75]

type Vector = [number, number, number]

/** The middle of a duct from the unit to its opening, and which way that looks. */
interface Laid {
  route: Point[]
  towards: Point
}

const add = (a: Point, b: Point, times = 1): Vector => [
  a[0] + b[0] * times,
  a[1] + b[1] * times,
  a[2] + b[2] * times,
]

const sizeOf = ({ sizes }: Connection, id: string, usual: number): number => {
  const value = sizes?.[id]?.value
  return typeof value === 'number' ? value : usual
}

/** Where a duct ends in a room or outdoors. */
export interface Opening {
  /** `null` is outdoors. */
  room: string | null
  at: Point
  /** Which way the air goes on from here, or comes from. */
  towards: Point
  /** Whether the air normally comes out of it. */
  isOutlet: boolean
}

/** A duct or a pipe as it is drawn. */
export interface ConnectionWay extends Way {
  opening?: Opening
}

export interface Connections {
  /** The ducts and the pipes, each in a group of their own. */
  object: Group
  ducts: Group
  pipes: Group
  /** By the id of the connection. */
  ways: ReadonlyMap<string, ConnectionWay>
}

/** Draws the ducts and the water pipes between the equipment, the rooms and the outdoors. */
export function createConnections(
  { connections, rooms }: Pick<Model, 'connections' | 'rooms'>,
  equipment: ReadonlyMap<string, EquipmentModel>,
  materials: Materials,
): Connections {
  const [ducts, pipes] = [new Parts(), new Parts()]
  const ways = new Map<string, ConnectionWay>()
  const portAt = ({ id, port }: End): Port | undefined => equipment.get(id)?.ports[port]

  for (const connection of connections) {
    const { medium, from, to } = connection
    const [start, end] = [portAt(from), portAt(to)]
    if (medium === 'water' && start && end) {
      const radius = sizeOf(connection, 'diameter', 16) / 2000 + 0.001
      const [a, b] = [equipment.get(from.id), equipment.get(to.id)]
      if (a && b) {
        const route = addPipe(pipes, { port: start, model: a }, { port: end, model: b }, radius)
        ways.set(connection.id, { medium, route, radius, bend: PIPE_BEND, isOpen: false })
      }
    }
    const port = start ?? end
    if (medium === 'air' && port && !(start && end)) {
      const radius = sizeOf(connection, 'diameter', 250) / 2000
      const [unit, other] = start ? [from, to] : [to, from]
      const model = equipment.get(unit.id)
      const room = rooms.find(({ id }) => id === other.id)
      if (!model) continue
      const isOutlet = start !== undefined
      const { route, towards } = room
        ? addDuctToRoom(ducts, port, model, room, radius, isOutlet)
        : addDuctOutdoors(ducts, port, model, radius, isOutlet)
      const at = route.at(-1) ?? port.at
      ways.set(connection.id, {
        medium,
        route: isOutlet ? route : route.toReversed(),
        radius,
        bend: radius * DUCT_BEND,
        isOpen: false,
        opening: { room: room?.id ?? null, at, towards, isOutlet },
      })
    }
  }
  const groups = { ducts: ducts.build(materials), pipes: pipes.build(materials) }
  groups.ducts.name = 'ducts'
  groups.pipes.name = 'pipes'
  const object = new Group().add(groups.ducts, groups.pipes)
  object.name = 'connections'
  return { object, ...groups, ways }
}

/** Whether another duct leaves the unit on the same side, above this one. */
const hasDuctAbove = ({ at, towards }: Port, { ports }: EquipmentModel): boolean =>
  Object.values(ports).some(
    (it) =>
      it !== undefined &&
      it.towards[0] === towards[0] &&
      it.towards[2] === towards[2] &&
      it.towards[1] === 0 &&
      it.at[1] > at[1] + 0.01,
  )

const NORTH_TO_Z = -1

/** The inside of a room on the stage: from its lowest corner to its highest one. */
function insideOf({ position: at, size }: Room): { from: Point; to: Point } {
  const [south, north] = [at.y_m * NORTH_TO_Z, (at.y_m + size.depth_m) * NORTH_TO_Z]
  return {
    from: [at.x_m, at.z_m, north],
    to: [at.x_m + size.width_m, at.z_m + size.height_m, south],
  }
}

const within = (value: number, from: number, to: number) => Math.min(to, Math.max(from, value))

function addDuctToRoom(
  parts: Parts,
  port: Port,
  model: EquipmentModel,
  room: Room,
  radius: number,
  isSupply: boolean,
): Laid {
  const { from, to } = insideOf(room)
  const { at, towards } = port
  const floor = model.bounds.min.y
  const isLower = hasDuctAbove(port, model)
  // The axis along which the unit stands, and the one across it
  const [along, across] = Math.abs(towards[0]) > 0.5 ? ([0, 2] as const) : ([2, 0] as const)
  const isBelow = floor >= to[1] - 0.01
  // Going down, the upper one has to pass the lower one. Going up, it is the other way round.
  const isNear = isBelow === isLower
  const out = add(at, towards, isNear ? NEAR : FAR)
  const outwards = towards[along] > 0 ? 1 : -1

  const margin = radius + 0.4
  const high = to[1] - radius - 0.06
  const route: Vector[] = [[...at], out]
  // The two openings are far apart, so that the fresh air passes the whole room.
  const share = isNear === outwards > 0 ? 0.27 : 0.73
  const last: Vector = [...out]
  if (isBelow) {
    out[across] = within(at[across], from[across] + margin, to[across] - margin)
    if (Math.abs(out[across] - at[across]) > 0.01) route[1] = add(at, towards, isNear ? NEAR : FAR)
    if (route[1] !== out) route.push(out)
    last[across] = out[across]
    last[along] = from[along] + (to[along] - from[along]) * share
    last[1] = high
    route.push([out[0], high, out[2]], last)
    // The collar where it goes through the floor
    parts.add(
      'galvanised',
      ring(radius, radius + 0.07, 0.012),
      [out[0], floor + 0.008, out[2]],
      [0, 0, Math.PI / 2],
    )
  } else {
    last[1] = Math.max(high, at[1])
    route.push([...last])
    last[across] = within(at[across], from[across] + 1.2, to[across] - 1.2)
    route.push([...last])
    last[along] = within(out[along], from[along] + margin, to[along] - margin)
    route.push([...last])
  }
  addDuct(parts, route, radius)

  // The opening below the end: a cone that spreads the air, or a grille
  const [x, , z] = last
  const under = last[1] - radius
  parts.add('galvanised', cylinder(radius * 0.72, 0.1, 32), [x, under - 0.02, z])
  if (isSupply) {
    parts.add('white', cylinder(radius * 1.45, 0.045, 48, radius * 0.75), [x, under - 0.085, z])
    parts.add('white', cylinder(radius * 0.85, 0.012, 40), [x, under - 0.125, z])
  } else {
    parts.add('white', roundedBox(radius * 2.6, 0.03, radius * 2.6, 0.008), [x, under - 0.08, z])
    for (let i = -4; i <= 4; i++) {
      const at0 = [x, under - 0.097, z + i * radius * 0.26] as const
      parts.add('dark', box(radius * 2.3, 0.004, radius * 0.1), at0)
    }
  }
  return { route: [...route, [x, under - 0.12, z]], towards: [0, -1, 0] }
}

function addDuctOutdoors(
  parts: Parts,
  port: Port,
  model: EquipmentModel,
  radius: number,
  isExhaust: boolean,
): Laid {
  const { at, towards } = port
  if (!isExhaust) {
    const end = add(at, towards, INTAKE)
    addDuct(parts, [at, end], radius)
    addLouvre(parts, end, towards, radius)
    return { route: [at, end], towards }
  }
  const out = add(at, towards, NEAR)
  const top: Point = [out[0], model.bounds.min.y + EXHAUST, out[2]]
  addDuct(parts, [at, out, top], radius)
  // A hat keeps the rain out.
  const [x, y, z] = top
  parts.add('galvanised', cylinder(radius * 1.25, 0.16, 36), [x, y + 0.02, z])
  parts.add('galvanised', cylinder(radius * 1.7, 0.13, 36, radius * 0.25), [x, y + 0.29, z])
  parts.add('galvanised', cylinder(radius * 1.7, 0.012, 36), [x, y + 0.222, z])
  for (let i = 0; i < 4; i++) {
    const angle = (i * Math.PI) / 2 + 0.6
    const [dx, dz] = [Math.cos(angle) * radius * 1.1, Math.sin(angle) * radius * 1.1]
    parts.add('steel', cylinder(0.006, 0.16, 8), [x + dx, y + 0.15, z + dz])
  }
  return { route: [at, out, top], towards: [0, 1, 0] }
}

/** A frame with sloping blades that let air in and keep snow out. */
function addLouvre(parts: Parts, at: Point, towards: Point, radius: number): void {
  const isAlongX = Math.abs(towards[0]) > 0.5
  const turn: Point = [
    0,
    isAlongX ? (towards[0] > 0 ? 0 : Math.PI) : towards[2] > 0 ? -Math.PI / 2 : Math.PI / 2,
    0,
  ]
  const size = radius * 2.7
  const louvre = (shape: ReturnType<typeof box>, x: number, y: number, z = 0) => {
    parts.add('aluminium', shape.translate(x, y, z), at, turn)
  }
  for (const side of [-1, 1]) {
    louvre(box(0.05, 0.03, size), 0.02, (side * size) / 2)
    louvre(box(0.05, size, 0.03), 0.02, 0, (side * size) / 2)
  }
  const blades = 7
  for (let i = 0; i < blades; i++) {
    const y = ((i + 0.5) / blades - 0.5) * (size - 0.03)
    louvre(box(0.004, 0.05, size - 0.02).rotateZ(0.7), 0.024, y)
  }
}

/** A round duct with its joints, and a soft sleeve that keeps the shaking of the unit out of it. */
function addDuct(parts: Parts, route: readonly Point[], radius: number): void {
  const bend = radius * DUCT_BEND
  parts.add('galvanised', pipe(route, radius, bend, 40))
  const [start, next] = route
  if (start && next) {
    const [towards] = direction(start, next)
    placeRing(parts, 'galvanised', radius, 0.05, 0.02, add(start, towards, 0.01), towards)
    placeRing(parts, 'black', radius, 0.012, 0.075, add(start, towards, 0.06), towards)
    for (const at of [0.02, 0.1]) {
      placeRing(parts, 'steel', radius, 0.015, 0.012, add(start, towards, at), towards)
    }
  }
  route.slice(1).forEach((end, i) => {
    const from = route[i] ?? end
    const [towards, length] = direction(from, end)
    const [first, last] = [i === 0 ? 0.14 : bend, i === route.length - 2 ? 0.02 : bend]
    const free = length - first - last
    if (free < 0.02) return
    // The joint after each bend, and one for every length of duct
    const pieces = Math.max(1, Math.ceil(free / 1.25))
    for (let k = i === 0 ? 1 : 0; k <= pieces; k++) {
      if (k === pieces && i === route.length - 2) continue
      const at = add(from, towards, first + (free * k) / pieces)
      placeRing(parts, 'galvanised', radius, 0.007, 0.035, at, towards)
    }
  })
}

function direction(a: Point, b: Point): [Point, number] {
  const length = Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2])
  if (length === 0) return [[1, 0, 0], 0]
  return [[(b[0] - a[0]) / length, (b[1] - a[1]) / length, (b[2] - a[2]) / length], length]
}

function placeRing(
  parts: Parts,
  material: 'galvanised' | 'black' | 'steel' | 'red' | 'blue',
  radius: number,
  thickness: number,
  length: number,
  at: Point,
  towards: Point,
): void {
  const turn: Point =
    Math.abs(towards[1]) > 0.5
      ? [0, 0, Math.PI / 2]
      : Math.abs(towards[2]) > 0.5
        ? [0, Math.PI / 2, 0]
        : [0, 0, 0]
  parts.add(material, ring(radius * 0.98, radius + thickness, length, 40), at, turn)
}

interface PipeEnd {
  port: Port
  model: EquipmentModel
}

/**
 * A copper pipe along the axes. It goes over a unit that it joins from above. Gives its middle.
 */
function addPipe(parts: Parts, from: PipeEnd, to: PipeEnd, radius: number): Point[] {
  const isBig = ({ model: { bounds } }: PipeEnd) => bounds.max.x - bounds.min.x > 1
  const [unit, other] = isBig(from) ? [from, to] : [to, from]
  const isReturn = unit === from
  const colour = isReturn ? 'blue' : 'red'
  const { at, towards } = other.port
  let route: Point[]
  if (isBig(unit)) {
    const [x, , z] = unit.port.at
    const top = unit.model.bounds.max.y
    // The two pipes lie above each other, so that they can cross.
    const y = Math.min(unit.port.at[1] + 1, top) + PIPES_ABOVE[isReturn ? 1 : 0]
    const isUpright = Math.abs(towards[1]) > 0.5
    const turn = isUpright ? at : add(at, towards, 0.24)
    route = [unit.port.at, [x, y, z], [turn[0], y, z]]
    if (isUpright) route.push([turn[0], y, at[2]], at)
    else route.push([turn[0], at[1], z], [turn[0], at[1], at[2]], at)
    // What carries them, on the roof of the unit
    const middle = (unit.model.bounds.min.x + unit.model.bounds.max.x) / 2
    const edge = turn[0] > x ? unit.model.bounds.max.x : unit.model.bounds.min.x
    for (const share of [0.2, 0.85]) {
      const post = x + (edge - x) * share
      if (Math.abs(post - middle) > 4) continue
      if (isReturn) continue
      const inwards = z > unit.model.object.position.z ? -1 : 1
      const [height, depth] = [PIPES_ABOVE[1] + 0.02, Math.abs(z - unit.model.object.position.z)]
      const foot = depth - 0.13
      parts.add('galvanised', box(0.025, height, 0.012), [
        post,
        top + height / 2 - 0.01,
        unit.model.object.position.z - inwards * foot,
      ])
      for (const above of PIPES_ABOVE) {
        parts.add('galvanised', box(0.025, 0.006, 0.14), [
          post,
          top + above - radius - 0.004,
          z + inwards * 0.065,
        ])
        parts.add(
          'steel',
          torus(radius + 0.002, 0.002),
          [post, top + above, z],
          [0, Math.PI / 2, 0],
        )
      }
    }
  } else {
    const upright = Math.abs(towards[1]) > 0.5 ? other : unit
    const level = upright === other ? unit : other
    const corner: Point = [upright.port.at[0], level.port.at[1], upright.port.at[2]]
    route = [upright.port.at, corner, level.port.at]
  }
  route = route.filter((point, i) => {
    const before = route[i - 1]
    return !before || direction(before, point)[1] > 1e-4
  })
  parts.add('cutCopper', pipe(roundCorners(route, PIPE_BEND), radius, 0, 16))
  // Red is the hot supply and blue is the return, as on real pipes.
  const [start, next] = [route[0], route[1]]
  if (start && next) {
    const [way] = direction(start, next)
    placeRing(parts, colour, radius, 0.0025, 0.05, add(start, way, 0.12), way)
  }
  const isForwards = start !== undefined && direction(start, from.port.at)[1] < 1e-3
  return isForwards ? route : route.toReversed()
}

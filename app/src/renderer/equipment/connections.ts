import { Group, type Object3D } from 'three/webgpu'
import type { Connection, End, Model, Room } from '../../shared/api'
import {
  addDuct,
  addPipe,
  bendOf,
  direction,
  ductBend,
  FOAM,
  type RoutedPipe,
  routeOnStage,
  shareOf,
  tidyRoute,
} from '../building/routes'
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
import { coolingOf } from './cooling'
import type { Branch, EquipmentModel, Port, Way } from './model'
import { tapWaterOf } from './tap-water'
import { ring } from './parts/shapes'
import { typeOf } from './type'

/** How far from the unit a duct turns: the first one, and one that has to go around it. */
const [NEAR, FAR] = [0.42, 0.92]
/** How far an inlet from outdoors is from the unit, and how high air is blown out above its floor. */
const [INTAKE, EXHAUST] = [1.05, 3.55]
/** From the top of a unit to the pipes above it. */
const PIPES_ABOVE = [0.28, 0.36] as const

/** How thick a cable is drawn, and how it bends. From the 3D design: the real one is thinner. */
export const CABLE = { radius: 0.017, bend: 0.08 }

/** Thin pipes with refrigerant are drawn a little wider than they are, or nobody would see them, in metres. */
const [THINNEST, DRAWN_WIDER] = [0.0115, 1.2]
/** How thick a pipe with refrigerant is drawn, for its real radius in metres. */
const drawnAs = (radius: number): number => Math.max(THINNEST, radius * DRAWN_WIDER)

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
  /** Its own radius, where the air passes several of them at once. */
  radius?: number
}

/** A duct, a pipe or a cable as it is drawn. */
export interface ConnectionWay extends Way {
  opening?: Opening
  /** All of them, when it is a machine that has several and no duct. */
  openings?: readonly Opening[]
}

export interface Connections {
  object: Group
  /** By the id of the connection. */
  ways: ReadonlyMap<string, ConnectionWay>
}

/**
 * Draws the ducts, the water pipes and the cables between the equipment, the rooms and the outdoors. Each
 * connection is a group with its id as its name, so that it can fade by itself. What several pipes with
 * refrigerant share is a group too: `carriedBy` says which ones are in it.
 */
export function createConnections(
  model: Pick<Model, 'connections' | 'rooms' | 'equipment' | 'own_equipment_types'>,
  equipment: ReadonlyMap<string, EquipmentModel>,
  materials: Materials,
): Connections {
  const { connections, rooms } = model
  const { cold } = tapWaterOf(model)
  const cooled = coolingOf(model).connections
  const group = new Group()
  group.name = 'connections'
  const ways = new Map<string, ConnectionWay>()
  const portAt = ({ id, port }: End): Port | undefined => equipment.get(id)?.ports[port]

  const shared = sharedRefrigerant(model, portAt)
  for (const { ids, route, radius, foam } of shared.pieces) {
    const parts = new Parts()
    addPipe(parts, route, radius, null, foam)
    const drawn = parts.build(materials)
    drawn.name = ids.length === 1 ? (ids[0] ?? '') : `${ids.join(' ')} together`
    drawn.userData['carries'] = ids
    group.add(drawn)
  }

  for (const connection of connections) {
    const { id, medium, from, to } = connection
    const way = shared.ways.get(id)
    if (way) {
      ways.set(id, way)
      continue
    }
    const parts = new Parts()
    const [start, end] = [portAt(from), portAt(to)]
    const given = connection.route && routeOnStage(connection.route, start, end)
    if (medium === 'water') {
      const radius = sizeOf(connection, 'diameter', 16) / 2000 + 0.001
      const [a, b] = [equipment.get(from.id), equipment.get(to.id)]
      let route = given
      const isCold = isReturn(connection) || cold.has(id) || cooled.has(id)
      if (given) addPipe(parts, given, radius, isCold ? 'blue' : 'red')
      else if (start && end && a && b) {
        route = addPipeBetween(
          parts,
          { port: start, model: a },
          { port: end, model: b },
          radius,
          cold.has(id) || cooled.has(id),
        )
      }
      if (route) ways.set(id, { medium, route, radius, bend: bendOf(radius), isOpen: false })
    }
    if (medium === 'refrigerant') {
      const radius = drawnAs(sizeOf(connection, 'diameter', 12) / 2000)
      const [a, b] = [equipment.get(from.id), equipment.get(to.id)]
      const route = given ?? cableBetween(a, b)
      if (route.length > 1) {
        const foam = hasColdGas(model, connection) ? FOAM : 0
        addPipe(parts, route, radius, null, foam)
        ways.set(id, { medium, route, radius, bend: bendOf(radius, foam), isOpen: false })
      }
    }
    // A duct from one piece of equipment to another, such as from a unit to a damper
    if (medium === 'air' && start && end) {
      const radius = sizeOf(connection, 'diameter', 250) / 2000
      const route = given ?? squareRoute(start.at, end.at)
      const [a, b] = [equipment.get(from.id), equipment.get(to.id)]
      const isFromUnit = a !== undefined && isLong(a)
      const isAtUnit = isFromUnit || (b !== undefined && isLong(b))
      addDuct(parts, isFromUnit ? route : route.toReversed(), radius, isAtUnit)
      ways.set(id, { medium, route, radius, bend: ductBend(radius), isOpen: false })
    }
    if (medium === 'electricity') {
      const route = given ?? cableBetween(equipment.get(from.id), equipment.get(to.id))
      if (route.length > 1) {
        parts.add('black', pipe(roundCorners(route, CABLE.bend), CABLE.radius, 0, 8))
        ways.set(id, { medium, route, ...CABLE, isOpen: false })
      }
    }
    const port = start ?? end
    if (medium === 'air' && port?.openings && !(start && end)) {
      const isOutlet = start !== undefined
      const [first] = port.openings
      if (!first) continue
      const { at, towards, radius } = first
      const openings = port.openings.map((it): Opening => ({ ...it, room: null, isOutlet }))
      // There is no duct, so nothing is drawn but the air outside.
      ways.set(id, {
        medium,
        route: [at, add(at, towards)],
        radius,
        bend: 0,
        isOpen: true,
        branches: [],
        openings,
      })
      continue
    }
    if (medium === 'air' && port && !(start && end)) {
      const radius = sizeOf(connection, 'diameter', 250) / 2000
      const [unit, other] = start ? [from, to] : [to, from]
      const unitModel = equipment.get(unit.id)
      const room = rooms.find((it) => it.id === other.id)
      if (!unitModel) continue
      const isOutlet = start !== undefined
      const { route, towards } = given
        ? addDuctAlong(
            parts,
            isOutlet ? given : given.toReversed(),
            radius,
            room,
            isOutlet,
            unitModel,
          )
        : room
          ? addDuctToRoom(parts, port, unitModel, room, radius, isOutlet)
          : addDuctOutdoors(parts, port, unitModel, radius, isOutlet)
      const at = route.at(-1) ?? port.at
      ways.set(id, {
        medium,
        route: isOutlet ? route : route.toReversed(),
        radius,
        bend: ductBend(radius),
        isOpen: false,
        opening: { room: room?.id ?? null, at, towards, isOutlet },
      })
    }
    const drawn = parts.build(materials)
    drawn.name = id
    group.add(drawn)
  }
  return { object: group, ways }
}

/** The connections that a drawn pipe, duct or cable belongs to, by their ids. */
export const carriedBy = ({ name, userData }: Object3D): readonly string[] =>
  (userData['carries'] as readonly string[] | undefined) ?? [name]

type Joined = Pick<Model, 'connections' | 'equipment' | 'own_equipment_types'>

/**
 * Whether a pipe takes cold gas back to a compressor. It is then insulated, or the water in the air would
 * drip from it. All other pipes with refrigerant are bare copper.
 */
function hasColdGas(model: Joined, { to }: Pick<Connection, 'to'>): boolean {
  const body = typeOf(model, to.id)?.body ?? []
  return body.some(
    ({ type, paths }) => type === 'compressor' && paths['refrigerant']?.from === to.port,
  )
}

/**
 * The pipes with refrigerant that have a route and share one end with others, such as those to all
 * cabinets of a store. They are one thick pipe as far as they go the same way.
 */
function sharedRefrigerant(model: Joined, portAt: (end: End) => Port | undefined) {
  const pipes = model.connections.filter((it) => it.medium === 'refrigerant' && it.route)
  const keyOf = ({ id, port }: End) => `${id}/${port}`
  const counts = new Map<string, number>()
  for (const end of pipes.flatMap(({ from, to }) => [from, to])) {
    counts.set(keyOf(end), (counts.get(keyOf(end)) ?? 0) + 1)
  }
  const pieces: {
    ids: readonly string[]
    route: readonly Point[]
    radius: number
    foam: number
  }[] = []
  const ways = new Map<string, ConnectionWay>()
  for (const [end, count] of counts) {
    if (count < 2) continue
    const here = pipes.filter(({ from, to }) => keyOf(from) === end || keyOf(to) === end)
    const routes = new Map<string, Point[]>()
    const routed = here.map((it): RoutedPipe => {
      const route = routeOnStage(it.route ?? [], portAt(it.from), portAt(it.to))
      routes.set(it.id, route)
      const isForwards = keyOf(it.from) === end
      const radius = sizeOf(it, 'diameter', 12) / 2000
      return { id: it.id, route: isForwards ? route : route.toReversed(), radius }
    })
    const [first] = here
    const foam = first && hasColdGas(model, first) ? FOAM : 0
    const isForwards = first !== undefined && keyOf(first.from) === end
    const branches = new Map<string, Branch[]>()
    for (const { ids, route, radius: real, shares } of shareOf(routed)) {
      const [owner = '', ...others] = ids
      const [from, to] = shares[0] ?? [0, 1]
      const radius = drawnAs(real)
      const line = isForwards ? route : route.toReversed()
      pieces.push({ ids, route: line, radius, foam })
      const branch: Branch = {
        route: line,
        radius,
        done: isForwards ? [from, to] : [1 - to, 1 - from],
        beside: 1,
        bend: bendOf(radius, foam),
        isPipe: true,
        ...(others.length > 0 && { mixedWith: others }),
      }
      branches.set(owner, [...(branches.get(owner) ?? []), branch])
    }
    for (const { id, radius } of routed) {
      ways.set(id, {
        medium: 'refrigerant',
        route: routes.get(id) ?? [],
        radius: drawnAs(radius),
        bend: bendOf(drawnAs(radius), foam),
        isOpen: false,
        branches: branches.get(id) ?? [],
      })
    }
  }
  return { pieces, ways }
}

/** Whether it is as long as a unit with fans in it. A valve or a damper is much shorter. */
const isLong = ({ bounds }: EquipmentModel): boolean =>
  Math.max(bounds.max.x - bounds.min.x, bounds.max.z - bounds.min.z) > 1

/** Along the axes from one place to another, for a duct without a route in the building file. */
const squareRoute = (from: Point, to: Point): Point[] =>
  tidyRoute([from, [to[0], from[1], from[2]], [to[0], from[1], to[2]], to])

/** A way for a cable that has none in its file: over the higher one of the two, and down on both. */
function cableBetween(from: EquipmentModel | undefined, to: EquipmentModel | undefined): Point[] {
  if (!from || !to) return []
  const [start, end] = [from, to].map(({ bounds: { min, max } }): Point => {
    return [(min.x + max.x) / 2, max.y, (min.z + max.z) / 2]
  }) as [Point, Point]
  const high = Math.max(start[1], end[1]) + 0.25
  return [start, [start[0], high, start[2]], [end[0], high, start[2]], [end[0], high, end[2]], end]
}

/** Whether a pipe takes the water back to where it is heated. The names of its ports tell. */
const isReturn = ({ from, to }: Connection): boolean =>
  [from, to].some(({ port }) => port.includes('return'))

/** A duct from a unit along the route in the building file, with what is at its other end. */
function addDuctAlong(
  parts: Parts,
  route: readonly Point[],
  radius: number,
  room: Room | undefined,
  isOutlet: boolean,
  model: EquipmentModel,
): Laid {
  addDuct(parts, route, radius, isLong(model))
  const last = route.at(-1) ?? [0, 0, 0]
  const [towards] = direction(route.at(-2) ?? last, last)
  if (room) {
    return {
      route: [...route, addOpeningBelow(parts, last, radius, isOutlet)],
      towards: [0, -1, 0],
    }
  }
  if (towards[1] > 0.5) addHat(parts, last, radius)
  else addLouvre(parts, last, towards, radius)
  return { route: [...route], towards }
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
  return { route: [...route, addOpeningBelow(parts, last, radius, isSupply)], towards: [0, -1, 0] }
}

/** The opening below the end of a duct in a room: a cone that spreads the air, or a grille. */
function addOpeningBelow(parts: Parts, [x, y, z]: Point, radius: number, isSupply: boolean): Point {
  const under = y - radius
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
  return [x, under - 0.12, z]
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
  addHat(parts, top, radius)
  return { route: [at, out, top], towards: [0, 1, 0] }
}

/** A hat on a duct that ends in the open. It keeps the rain out. */
function addHat(parts: Parts, [x, y, z]: Point, radius: number): void {
  parts.add('galvanised', cylinder(radius * 1.25, 0.16, 36), [x, y + 0.02, z])
  parts.add('galvanised', cylinder(radius * 1.7, 0.13, 36, radius * 0.25), [x, y + 0.29, z])
  parts.add('galvanised', cylinder(radius * 1.7, 0.012, 36), [x, y + 0.222, z])
  for (let i = 0; i < 4; i++) {
    const angle = (i * Math.PI) / 2 + 0.6
    const [dx, dz] = [Math.cos(angle) * radius * 1.1, Math.sin(angle) * radius * 1.1]
    parts.add('steel', cylinder(0.006, 0.16, 8), [x + dx, y + 0.15, z + dz])
  }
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

interface PipeEnd {
  port: Port
  model: EquipmentModel
}

/**
 * A pipe along the axes, for a connection without a route in the building file. It goes over a unit
 * that it joins from above. Gives its middle.
 */
function addPipeBetween(
  parts: Parts,
  from: PipeEnd,
  to: PipeEnd,
  radius: number,
  isCold: boolean,
): Point[] {
  const isBig = ({ model: { bounds } }: PipeEnd) => bounds.max.x - bounds.min.x > 1
  const [unit, other] = isBig(from) ? [from, to] : [to, from]
  const isReturn = unit === from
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
  route = tidyRoute(route)
  addPipe(parts, route, radius, isReturn || isCold ? 'blue' : 'red')
  const [start] = route
  const isForwards = start !== undefined && direction(start, from.port.at)[1] < 1e-3
  return isForwards ? route : route.toReversed()
}

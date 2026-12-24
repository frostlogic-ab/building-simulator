import { Group } from 'three/webgpu'
import type { Equipment, Position } from '../../shared/api'
import { cylinder, Parts, pipe, type Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { type EquipmentModel, type PlacedPart, type Port, standInPlace } from './model'
import { partNamed } from './parts'
import { insideOf } from './parts/casing'
import type { Extent, Part } from './parts/part'
import { ALONG_Z } from './parts/shapes'
import { type EquipmentType, isMovedByHand, type Shape, sizesOf } from './type'

/** The air flow in l/s of the unit that `look` in equipment.json is drawn for. */
const DRAWN_FOR = 150

/** The least free space between two parts, to reach them for cleaning. */
const CLEARANCE = 0.06

/** The pipes from the coil to the connections, in metres. */
const PIPE_RADIUS = 0.009

/** The parts that one stream of air passes, from where it enters to where it leaves. */
interface Stream {
  enters: string
  leaves: string
  parts: string[]
}

/**
 * How much higher and deeper the unit is than it is drawn. A larger air flow needs a larger
 * opening, but not in proportion: large units have faster air.
 */
export const scaleFor = (airFlow: number): number =>
  Math.min(4, Math.max(0.7, (airFlow / DRAWN_FOR) ** 0.325))

/**
 * Puts an air handling unit together from the parts that `look` in its equipment.json names. The
 * parts get their size from what they are made for, and the unit grows until all of them fit.
 */
export function createAhu(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const { size, shapes } = type.look
  const airFlow = equipment.sizes?.['air-flow']?.value
  const s = scaleFor(typeof airFlow === 'number' ? airFlow : DRAWN_FOR)
  const outside = { height: size.height_m * s, width: size.depth_m * s }
  const inside = insideOf(outside)
  const streams = airStreams(type)

  const make = (shape: Shape, room: Extent, doors: readonly number[] = []): Part => {
    const body = type.body.find(({ id }) => id === shape.part)
    const flow = directionOf(shape, shapes, streams)
    const request = {
      sizes: body ? sizesOf(body, equipment) : {},
      room,
      flow,
      byHand: isMovedByHand(type, shape.part),
      doors,
    }
    return partNamed(shape.shape)(request, materials)
  }

  // What the air passes comes first, because it decides how long the unit is.
  const isInStream = ({ shape, part }: Shape) =>
    shape !== 'gauge' && streams.some(({ parts }) => parts.includes(part ?? ''))
  const inStreams = shapes.filter(isInStream).map((shape) => {
    const isInAll = streams.every(({ parts }) => parts.includes(shape.part ?? ''))
    const height = isInAll ? 2 * inside.deck + inside.floor : inside.deck
    const made = make(shape, { length: size.width_m, height, width: inside.width })
    return { ...shape, made }
  })
  const { left, right, places } = layOut(inStreams, streams, size.width_m)
  const length = right - left
  const middle = (left + right) / 2

  const placeOf = ({ x_m: x, y_m: y, z_m: z }: Position): Point => {
    // Something that stands apart from the air moves along with what is nearest to it.
    const nearest = places.reduce((a, b) => (Math.abs(b.drawn - x) < Math.abs(a.drawn - x) ? b : a))
    const depth = size.depth_m / 2
    // Something in front of the unit keeps its distance to it.
    const front = Math.abs(y) < depth ? -y * s : -Math.sign(y) * (depth * s + Math.abs(y) - depth)
    return [x + nearest.moved - middle, z * s, front]
  }

  const object = new Group()
  const placed: PlacedPart[] = []
  const put = (part: PlacedPart, at: Point) => {
    part.made.object.position.set(...at)
    part.made.object.name = `${part.shape}${part.part ? ` ${part.part}` : ''}`
    object.add(part.made.object)
    placed.push(part)
    return at
  }
  for (const part of inStreams) put(part, placeOf(part.position))
  for (const shape of shapes.filter((it) => !isInStream(it))) {
    const isCasing = shape.shape === 'casing'
    const room = { length, ...outside }
    const doors = isCasing ? doorsBetween(placed, streams) : []
    const at = placeOf(shape.position)
    put({ ...shape, made: make(shape, room, doors) }, isCasing ? [0, at[1], 0] : at)
  }

  const ports = {
    ...airPorts(placed, streams, length),
    ...addWaterPipes(object, placed, type, outside.width / 2, materials),
  }
  return standInPlace(equipment, type, object, placed, ports)
}

/** Follows the air from each connection through the body. */
export function airStreams({ connections, body }: EquipmentType): Stream[] {
  const paths = body.flatMap(({ id, paths }) =>
    Object.values(paths).flatMap((path) => (path ? [{ id, ...path }] : [])),
  )
  return connections
    .filter(({ medium, direction }) => medium === 'air' && direction === 'in')
    .map(({ id: enters }) => {
      const parts: string[] = []
      let at = enters
      for (;;) {
        const next = paths.find(({ id, from }) => from === at && !parts.includes(id))
        if (!next) return { enters, leaves: at, parts }
        parts.push(next.id)
        at = next.to
      }
    })
}

/** Which way the air goes through a part, as the parts are drawn. */
function directionOf(
  { part }: Shape,
  shapes: readonly Shape[],
  streams: readonly Stream[],
): 1 | -1 {
  const stream = streams.find(({ parts }) => parts.includes(part ?? ''))
  const x = (id: string | undefined) =>
    shapes.find((it) => it.part === id && it.shape !== 'gauge')?.position.x_m ?? 0
  return x(stream?.parts.at(-1)) >= x(stream?.parts[0]) ? 1 : -1
}

/**
 * Finds where the parts stand along the unit. It starts at the part that all streams pass, and
 * goes outwards from there. A part that is larger than usual pushes the next ones away.
 */
function layOut(
  parts: readonly PlacedPart[],
  streams: readonly Stream[],
  drawnLength: number,
): { left: number; right: number; places: { drawn: number; moved: number }[] } {
  const inAll = (part: PlacedPart) => streams.every((it) => it.parts.includes(part.part ?? ''))
  const start = parts.find(inAll) ?? parts[0]
  if (!start) throw new Error('A unit needs something that the air passes')
  const from = start.position.x_m
  const places = [{ drawn: from, moved: 0 }]
  const ends = [-1, 1].map((side) => {
    const wall = (side * drawnLength) / 2
    const reached = streams.map((stream) => {
      const row = parts
        .filter((it) => it !== start && stream.parts.includes(it.part ?? ''))
        .filter((it) => (it.position.x_m - from) * side > 0)
        .sort((a, b) => (a.position.x_m - b.position.x_m) * side)
      let before = { drawn: from, at: from, made: start.made }
      for (const { position, made } of row) {
        const usual = Math.abs(position.x_m - before.drawn)
        const longer = Math.max(0, made.longerBy) / 2 + Math.max(0, before.made.longerBy) / 2
        const needed = (made.extent.length + before.made.extent.length) / 2 + CLEARANCE
        // What is drawn close together, such as a damper at the end, may stay so.
        const at = before.at + side * Math.max(usual + longer, Math.min(needed, usual + 1))
        places.push({ drawn: position.x_m, moved: at - position.x_m })
        before = { drawn: position.x_m, at, made }
      }
      const rest = Math.abs(wall - before.drawn) + Math.max(0, before.made.longerBy) / 2
      return before.at + side * rest
    })
    const end = side < 0 ? Math.min(...reached) : Math.max(...reached)
    places.push({ drawn: wall, moved: end - wall })
    return end
  })
  return { left: ends[0] ?? 0, right: ends[1] ?? 0, places }
}

/** The middles of the gaps between the parts of the first stream. The doors meet there. */
function doorsBetween(placed: readonly PlacedPart[], [stream]: readonly Stream[]): number[] {
  const row = placed
    .filter(({ shape, part }) => shape !== 'gauge' && stream?.parts.includes(part ?? ''))
    .map(({ made }) => ({ x: made.object.position.x, half: made.extent.length / 2 }))
    .sort((a, b) => a.x - b.x)
  return row.slice(1).map((after, i) => {
    const before = row[i] ?? after
    return (before.x + before.half + after.x - after.half) / 2
  })
}

/** Air enters and leaves through the ends of the unit. */
function airPorts(
  placed: readonly PlacedPart[],
  streams: readonly Stream[],
  length: number,
): Record<string, Port> {
  const ports: Record<string, Port> = {}
  for (const { enters, leaves, parts } of streams) {
    for (const [connection, id, other] of [
      [enters, parts[0], parts.at(-1)],
      [leaves, parts.at(-1), parts[0]],
    ] as const) {
      const place = (part: string | undefined) =>
        placed.find((it) => it.part === part && it.shape !== 'gauge')?.made.object.position
      const [here, there] = [place(id), place(other)]
      if (!here || !there) continue
      const side = here.x >= there.x ? 1 : -1
      ports[connection] = { at: [(side * length) / 2, here.y, 0], towards: [side, 0, 0] }
    }
  }
  return ports
}

/** Joins the coil to its valve, and brings the pipes to the front of the unit. */
function addWaterPipes(
  object: Group,
  placed: readonly PlacedPart[],
  { connections, body }: EquipmentType,
  front: number,
  materials: Materials,
): Record<string, Port> {
  const [coil, valve] = ['coil', 'valve'].map((name) => placed.find((it) => it.shape === name))
  const [inlet, outlet] = [coil?.made.ports['inlet'], coil?.made.ports['outlet']]
  if (!coil || !valve || !inlet || !outlet) return {}
  const from = coil.made.object.position
  const { object: valveObject, extent } = valve.made
  const { z } = valveObject.position
  // The valve hangs in the pipe, right above where the water enters the coil.
  valveObject.position.x = from.x + inlet[0]
  const top = valveObject.position.y + extent.height / 2

  const pipes = new Parts()
  const goOut = ([x, y, depth]: Point, up: number) => {
    const [px, py] = [from.x + x, from.y + y]
    const route: Point[] = [
      [px, py, from.z + depth],
      [px, py, z],
      [px, up, z],
    ]
    pipes.add('copper', pipe(route, PIPE_RADIUS, 0.04, 16))
    // The ring where it goes through the door
    pipes.add('brass', cylinder(PIPE_RADIUS * 2.1, 0.008, 28), [px, py, front + 0.004], ALONG_Z)
    pipes.add('black', cylinder(PIPE_RADIUS * 2.6, 0.004, 28), [px, py, front + 0.001], ALONG_Z)
    return [px, up, z] as const
  }
  goOut(inlet, top - extent.height)
  const back = goOut(outlet, top)
  const group = pipes.build(materials)
  group.name = 'pipes'
  object.add(group)

  const connected = (id: string | undefined, end: 'from' | 'to') => {
    const place = body.find((it) => it.id === id)?.paths['water']?.[end]
    return connections.find((it) => it.id === place)?.id
  }
  const ports: Record<string, Port> = {}
  const [supply, back0] = [connected(valve.part, 'from'), connected(coil.part, 'to')]
  if (supply) ports[supply] = { at: [valveObject.position.x, top, z], towards: [0, 1, 0] }
  if (back0) ports[back0] = { at: back, towards: [0, 1, 0] }
  return ports
}

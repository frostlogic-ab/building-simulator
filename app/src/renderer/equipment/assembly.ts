import { Group, Vector3 } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { addPipe, bendOf, tidyRoute } from '../building/routes'
import { cylinder, Parts, type Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { keepApart, keepFading } from '../scene/paint'
import type { JoinedPart } from './assembled'
import { type Branch, type EquipmentModel, type Port, standInPlace, type Way } from './model'
import { partNamed } from './parts'
import { DOORS } from './parts/casing'
import { type Extent, stillPart } from './parts/part'
import { type EquipmentType, isMovedByHand, type Shape, sizesOf } from './type'

/**
 * Where a port is along the top, as a share of the width from the middle. The routes in the building
 * files begin there: those for water in the middles of equal pieces, and those for refrigerant at
 * both ends and evenly between them.
 */
export function portAcross(connections: EquipmentType['connections'], id: string): number {
  const medium = connections.find((it) => it.id === id)?.medium
  const same = connections.filter((it) => it.medium === medium)
  const index = same.findIndex((it) => it.id === id)
  if (medium === 'water') return ((index + 0.5) / same.length - 0.5) * 0.8
  return same.length > 1 ? (index / (same.length - 1) - 0.5) * 0.8 : 0
}

interface Placing {
  /** Turns the part around its middle, in radians. */
  readonly turn?: Point
  readonly scale?: number
  /** Whether it is only in the picture while the equipment is open. */
  readonly isInside?: boolean
  /** It is made smaller when it would be higher than this, in metres. */
  readonly highest?: number
  /** The colour of a machine. */
  readonly paint?: 'blue' | 'navy'
}

interface Pipe extends Pick<Way, 'medium' | 'radius'> {
  /** How thick the foam around a pipe with cold gas is, in metres. */
  readonly foam?: number
}

/**
 * Puts equipment together from the parts that `look` in its equipment.json names, with pipes that
 * are laid by hand. Everything is in the coordinates of the equipment: x to the right, y up from its
 * underside, and z to the front.
 */
export class Assembly {
  /** What does not move. */
  readonly still = new Parts()
  /** What turns to glass when the equipment is opened. */
  readonly doors = new Parts()
  /**
   * What is only in the picture while the equipment is open, because something solid hides it
   * otherwise. Leaving it out saves time where there are many.
   */
  readonly within = new Parts()
  readonly size: EquipmentType['look']['size']
  readonly ports: Record<string, Port> = {}
  readonly ways: Record<string, Way> = {}
  /** The pipes where sensors are, by the place that they measure, where it cannot be worked out. */
  readonly measured: Record<string, readonly Point[]> = {}
  /** Whether its labels stand beside all of it. A long machine would be hidden by them otherwise. */
  labelsBeside = false
  private readonly object = new Group()
  private readonly inside = new Group()
  private readonly placed: JoinedPart[] = []

  constructor(
    private readonly equipment: Equipment,
    private readonly type: EquipmentType,
    private readonly materials: Materials,
  ) {
    this.size = type.look.size
  }

  /** The shapes with this name, in the order of equipment.json. */
  shapes(name: string): Shape[] {
    return this.type.look.shapes.filter(({ shape }) => shape === name)
  }

  /** Where `look` puts a shape. */
  placeOf({ position: { x_m: x, y_m: y, z_m: z } }: Shape): Point {
    return [x, z, -y]
  }

  /** Puts a part where `look` wants it, in a space of this size. */
  put(
    shape: Shape,
    room: Extent,
    { turn = [0, 0, 0], scale = 1, isInside = false, highest = Infinity, paint }: Placing = {},
  ): JoinedPart {
    const body = this.type.body.find(({ id }) => id === shape.part)
    const made = partNamed(shape.shape)(
      {
        sizes: body ? sizesOf(body, this.equipment) : {},
        room,
        flow: 1,
        byHand: isMovedByHand(this.type, shape.part),
        doors: [],
        ...(paint && { paint }),
      },
      this.materials,
    )
    const object = new Group().add(made.object)
    object.name = `${shape.shape}${shape.part ? ` ${shape.part}` : ''}`
    object.position.set(...this.placeOf(shape))
    object.rotation.set(...turn)
    object.scale.setScalar(Math.min(scale, highest / made.extent.height))
    object.updateMatrix()
    ;(isInside ? this.inside : this.object).add(object)
    const joints = Object.entries(made.ports).map(([id, at]): [string, Point] => [
      id,
      new Vector3(...at).applyMatrix4(object.matrix).toArray(),
    ])
    const part: JoinedPart = {
      ...shape,
      joints: Object.fromEntries(joints),
      made: {
        ...made,
        object,
        get seen() {
          return made.seen
        },
      },
    }
    this.placed.push(part)
    return part
  }

  /** Puts every shape with this name into the same space. */
  putAll(name: string, room: Extent, placing?: Placing): JoinedPart[] {
    return this.shapes(name).map((shape) => this.put(shape, room, placing))
  }

  /**
   * Says where the shape with this name is that the equipment draws itself, for the sensors on it.
   */
  mark(name: string, extent: Extent): void {
    const [shape] = this.shapes(name)
    if (!shape) return
    const object = new Group()
    object.position.set(...this.placeOf(shape))
    this.object.add(object)
    this.placed.push({ ...shape, joints: {}, made: stillPart(object, extent) })
  }

  /**
   * Lays a pipe along `route`, which belongs to a way such as `condenser/water`. What is in it is as
   * it is at the share `done` of that way: 0 where it enters the part, and 1 where it has left it.
   */
  pipe(way: string, route: readonly Point[], pipe: Pipe, done: 0 | 1, to = this.still): void {
    const line = tidyRoute(route)
    // Refrigerant is seen best in bare copper. Most pipes with cold gas are only insulated outside.
    addPipe(to, line, pipe.radius, null, pipe.foam ?? pipe.medium !== 'refrigerant')
    this.flow(way, line, pipe, [done, done])
  }

  /** Lets something flow along `route` where no pipe is drawn, such as between the plates of an exchanger. */
  flow(
    way: string,
    route: readonly Point[],
    { medium, radius, foam }: Pipe,
    done: Branch['done'],
  ): void {
    const before = this.ways[way]
    const bend = bendOf(radius, foam)
    const branches = [...(before?.branches ?? []), { route, radius, done, beside: 1, bend }]
    this.ways[way] = {
      medium,
      route: before?.route ?? route,
      radius: before?.radius ?? radius,
      bend,
      isOpen: false,
      branches,
    }
  }

  /** A port with a brass collar, where a pipe from outside joins from above. */
  portOnTop(id: string, at: Point, radius: number): void {
    this.still.add('brass', cylinder(radius * 1.7, 0.024, 6), [at[0], at[1] - 0.012, at[2]])
    this.ports[id] = { at, towards: [0, 1, 0] }
  }

  build(): EquipmentModel {
    const { object, inside, still, within, doors, materials } = this
    object.add(still.build(materials))
    inside.add(within.build(materials))
    const hasInside = inside.children.some(({ children }) => children.length > 0)
    keepApart(inside)
    if (hasInside) object.add(inside)
    const closed = doors.build(materials)
    closed.name = DOORS
    keepFading(closed)
    if (closed.children.length > 0) object.add(closed)
    const model = standInPlace(
      this.equipment,
      this.type,
      object,
      this.placed,
      this.ports,
      this.ways,
      this.measured,
      this.labelsBeside,
    )
    return hasInside ? { ...model, inside } : model
  }
}

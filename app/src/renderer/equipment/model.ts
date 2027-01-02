import { Box3, type Group, type Object3D, Vector3 } from 'three/webgpu'
import type { CaseNow, ElectricFlow, Equipment, FrostNow, PointId } from '../../shared/api'
import type { Point } from '../scene/geometry'
import type { FromAfar } from './crowd'
import { DOORS } from './parts/casing'
import type { Part, PartState, Status } from './parts/part'
import { hasLabel, type Measured, sensorPlace } from './sensors'
import type { EquipmentType, Shape } from './type'

/** The true state of the building, which the 3D view shows. */
export interface Readings {
  /** The true number of a point now, if it has one. */
  number(point: PointId): number | undefined
  /** Whether a switch or an alarm is on. */
  isOn(point: PointId): boolean
  /** Whether equipment has the electricity that it needs. Without this, all of it has. */
  hasPower?(equipment: string): boolean
  /** What passes a cable, a breaker or a meter, by the id that the core gives it. */
  electricity?(id: string): ElectricFlow | undefined
  /** Whether the breaker with this handle has switched itself off. */
  hasTripped?(point: PointId): boolean
  /** How strongly a lamp shines, from 0 to 1. */
  light?(equipment: string): number
  /** The calculated flow in l/s through a way, such as `taps-1/basin/cold`. It is 0 without one. */
  flow?(way: string): number
  /** What a controller says it does, such as `cabinet-1/defrost`. Nothing measures whether it is true. */
  status?(point: string): number | undefined
  /** The frost on an evaporator, such as `evaporator-1/coil`. It has none without one. */
  frost?(part: string): FrostNow | undefined
  /** The mist on a display case and what spills from it, such as `cabinet-1/case`. */
  case?(part: string): CaseNow | undefined
  /** How much of a receiver is liquid, such as `chiller-1/receiver`, from 0 to 1. */
  level?(part: string): number | undefined
}

/** Where a duct or a pipe joins, and which way it leaves. */
export interface Port {
  at: Point
  towards: Point
  /**
   * The places where air goes straight in or out, without any duct. It then has none, whatever the
   * building file says of its size.
   */
  openings?: readonly Mouth[]
}

/** An opening of a machine that moves air without a duct. */
export interface Mouth {
  at: Point
  towards: Point
  radius: number
}

/** The middle of the way that air, water or electricity takes, from where it normally comes to where it goes. */
export interface Way {
  medium: 'air' | 'water' | 'refrigerant' | 'electricity'
  route: readonly Point[]
  /** Of the duct or the pipe, or how far from the middle the air is. */
  radius: number
  /** From the middle to the inside of a bend. */
  bend: number
  /** Whether it is inside equipment, where no duct or pipe is around it. */
  isOpen: boolean
  /** All pieces of it, where it is not one line. They are drawn in place of `route`. */
  branches?: readonly Branch[]
  /** The top edge of what the water heats, where the air of the room rises. */
  warms?: { from: Point; to: Point; towards: Point }
  /** The middle of the underside of what the water heats, where heat radiates down. */
  radiates?: { from: Point; to: Point }
  /** The middle of the underside of what the water cools, where cold air sinks. */
  cools?: { from: Point; to: Point }
  /** Where fans blow the air into the room, and the middle of where they take it back. */
  blows?: { from: readonly Mouth[]; back: Point }
}

/** One piece of a way that splits up, or that has more than one temperature. */
export interface Branch {
  route: readonly Point[]
  radius: number
  /** How much of the change in temperature is done where it starts and where it ends: 0 to 1. */
  done: readonly [number, number]
  /** How many such pieces lie beside each other and share the flow. */
  beside: number
  /** The opening that all of them together leave for the flow, in m². It follows from `radius` without this. */
  area?: number
  /** From the middle to the inside of a bend, where that is not the one of the whole way. */
  bend?: number
  /** Whether it is one pipe, along which the medium changes evenly. */
  isPipe?: boolean
  /** Whether it falls through the air here, with no pipe around it. */
  falls?: boolean
  /** The other flows that are in it here, by their ids in the state of the core. */
  mixedWith?: readonly string[]
}

/** The way of cold air that falls out of something, from where it leaves to where it fades on the floor. */
export interface Spill {
  /** The part of the body that it falls out of. */
  readonly part: string
  /** In the middle of its width. */
  readonly route: readonly Point[]
  /** The direction of its width, and how wide it is. */
  readonly along: Point
  readonly wide: number
}

/** Where a sensor is in the building. */
export interface SensorPlace {
  /** Its id in equipment.json. */
  readonly id: string
  readonly at: Vector3
}

/** One piece of equipment in 3D, where it stands in the building. */
export interface EquipmentModel {
  readonly id: string
  readonly name: string
  readonly object: Object3D
  /** The space that it takes. */
  readonly bounds: Box3
  /** By the id of the connection in equipment.json. */
  readonly ports: Readonly<Partial<Record<string, Port>>>
  /** The ways through its parts, by part and path, such as `coil/water`. */
  readonly ways: Readonly<Record<string, Way>>
  /** Those that have a label in the picture. */
  readonly sensors: readonly SensorPlace[]
  /** Whether its labels stand beside all of it, and not beside what they point at. */
  readonly labelsBeside: boolean
  /** The space that each part of its body takes in the building, by its id in equipment.json. */
  readonly parts: ReadonlyMap<string, Box3>
  /** What closes it, if it can be opened. Without that, its inside can be seen. */
  readonly doors: Object3D | undefined
  /** What is only in the picture while it is open. */
  readonly inside?: Object3D
  /**
   * How far something is that goes on moving when the equipment is built again, by its name and from 0 to
   * 1. So the doors of a cabinet slide in when they are fitted.
   */
  readonly kept?: Record<string, number>
  /** Moves it on to the state in `readings`, so many seconds after the last time. */
  update(readings: Readings, seconds: number): void
  /** Where the cold air of a cabinet falls out through its front. */
  readonly spills?: Spill
  /** What can be drawn together with that of other equipment while the camera is far away. */
  readonly fromAfar?: readonly FromAfar[]
  /** Shows what can be seen from so far away, in metres. */
  seenFrom?(metres: number): void
  /** What can be seen of its state, in words. */
  describe(): string
}

/** A part in its place. */
export interface PlacedPart extends Shape {
  made: Part
}

/** What a gauge shows at the end of its scale, in Pa. */
const GAUGE_END = 300
/** One for refrigerant ends a little before its sensor does, in bar. */
const OF_SENSOR = 5 / 6
/** The wind in m/s that turns an anemometer at its full speed in the picture. */
const STRONG_WIND = 10

/** What moves the part that a shape shows. */
function stateOf(
  { shape, part }: Shape,
  type: EquipmentType,
  id: string,
  status: Status,
  readings: Readings,
): PartState {
  if (shape === 'anemometer') {
    const sensor = type.sensors.find(({ measures }) => measures === 'wind-speed')
    const wind = sensor ? readings.number(`${id}/${sensor.id}`) : undefined
    return { position: (wind ?? 0) / STRONG_WIND, status }
  }
  if (part === undefined) return { position: 0, status }
  const shown = shape === 'gauge' ? refrigerantGauge(type, id, part, readings) : undefined
  if (shown !== undefined) return { position: shown, status }
  if (shape === 'gauge') {
    const sensor = type.sensors.find(
      ({ measures }) => typeof measures === 'object' && measures['pressure-drop']?.part === part,
    )
    const pressure = sensor ? readings.number(`${id}/${sensor.id}`) : undefined
    return { position: (pressure ?? 0) / GAUGE_END, status }
  }
  if (shape === 'water-meter') {
    const [path] = Object.keys(type.body.find((it) => it.id === part)?.paths ?? {})
    return { position: readings.flow?.(`${id}/${part}/${path ?? ''}`) ?? 0, status }
  }
  if (shape === 'evaporator') {
    return { position: 0, status, frost: readings.frost?.(`${id}/${part}`)?.filled ?? 0 }
  }
  if (shape === 'receiver') {
    const level = readings.level?.(`${id}/${part}`)
    return { position: 0, status, ...(level !== undefined && { level }) }
  }
  const actuator = moverOf(type, part)
  if (!actuator) return { position: 0, status }
  const point = `${id}/${actuator.id}`
  const percent = readings.number(point) ?? (readings.isOn(point) ? 100 : 0)
  return { position: percent / 100, status }
}

/**
 * How far a gauge turns for the pressure of the refrigerant at one end of a part, from 0 to 1. `undefined`
 * where nothing measures it.
 */
function refrigerantGauge(
  { sensors, body }: EquipmentType,
  id: string,
  part: string,
  readings: Readings,
): number | undefined {
  const path = body.find((it) => it.id === part)?.paths['refrigerant']
  if (!path) return undefined
  const at = (place: string) =>
    sensors.find(
      ({ measures }) =>
        typeof measures === 'object' && measures['refrigerant-pressure']?.place === place,
    )
  const sensor = at(path.from) ?? at(path.to)
  const end = (sensor?.range?.max ?? 0) * OF_SENSOR
  return sensor && end > 0 ? (readings.number(`${id}/${sensor.id}`) ?? 0) / end : undefined
}

const moverOf = ({ actuators }: EquipmentType, part: string) =>
  actuators.find(({ moves }) => moves.includes(part))

/** What moves something by itself. */
const TURNS: ReadonlySet<string> = new Set(['pump', 'compressor'])

/** Equipment runs when it says so, or when a pump or a compressor in it turns. */
function statusOf(id: string, type: EquipmentType, readings: Readings): Status {
  if (readings.hasPower?.(id) === false) return 'dead'
  if (readings.isOn(`${id}/frost-alarm`)) return 'frost'
  const pumps = type.body.filter((part) => TURNS.has(part.type))
  const turns = pumps.some(({ id: part }) => {
    const mover = moverOf(type, part)
    return mover !== undefined && (readings.number(`${id}/${mover.id}`) ?? 0) > 0
  })
  return turns || readings.isOn(`${id}/running`) ? 'running' : 'stopped'
}

/**
 * Stands the equipment in its place in the building. `local` has the ports as seen from the middle
 * of its underside, with x to the right, y up and z to the front, and so has `ways`.
 */
export function standInPlace(
  equipment: Equipment,
  type: EquipmentType,
  object: Group,
  parts: readonly PlacedPart[],
  local: Readonly<Record<string, Port>>,
  ways: Readonly<Record<string, Way>> = {},
  measured: Measured = {},
  labelsBeside = false,
): EquipmentModel {
  const { id, name, position, rotation_deg: turned } = equipment
  object.name = id
  object.position.set(position.x_m, position.z_m, -position.y_m)
  object.rotation.y = (turned * Math.PI) / 180
  object.updateMatrixWorld(true)
  const tidy = (vector: Vector3): Point => {
    const [x, y, z] = vector.toArray().map((value) => Math.round(value * 1e6) / 1e6 + 0)
    return [x ?? 0, y ?? 0, z ?? 0]
  }
  const place = (at: Point) => tidy(new Vector3(...at).applyMatrix4(object.matrixWorld))
  const turn = (towards: Point) =>
    tidy(new Vector3(...towards).transformDirection(object.matrixWorld))
  const mouth = ({ at, towards, radius }: Mouth): Mouth => ({
    at: place(at),
    towards: turn(towards),
    radius,
  })
  const ports = Object.fromEntries(
    Object.entries(local).map(([port, { at, towards, openings }]): [string, Port] => [
      port,
      {
        at: place(at),
        towards: turn(towards),
        ...(openings && { openings: openings.map(mouth) }),
      },
    ]),
  )
  const waysInPlace = Object.fromEntries(
    Object.entries(ways).map(
      ([id, { branches, warms, radiates, cools, blows, ...way }]): [string, Way] => [
        id,
        {
          ...way,
          route: way.route.map(place),
          ...(branches && {
            branches: branches.map((it) => ({ ...it, route: it.route.map(place) })),
          }),
          ...(warms && {
            warms: { from: place(warms.from), to: place(warms.to), towards: turn(warms.towards) },
          }),
          ...(radiates && {
            radiates: { from: place(radiates.from), to: place(radiates.to) },
          }),
          ...(cools && { cools: { from: place(cools.from), to: place(cools.to) } }),
          ...(blows && { blows: { from: blows.from.map(mouth), back: place(blows.back) } }),
        },
      ],
    ),
  )
  const bounds = new Box3().setFromObject(object)
  return {
    id,
    name,
    object,
    bounds,
    ports,
    ways: waysInPlace,
    sensors: type.sensors
      .filter((it) => hasLabel(it, type))
      .map((sensor) => {
        const at = sensorPlace(sensor, type, parts, local, ways, measured)
        return {
          id: sensor.id,
          at: at
            ? new Vector3(...at).applyMatrix4(object.matrixWorld)
            : bounds.getCenter(new Vector3()),
        }
      }),
    labelsBeside,
    parts: spacesOf(parts),
    doors: object.getObjectByName(DOORS),
    update: (readings, seconds) => {
      const status = statusOf(id, type, readings)
      for (const part of parts) {
        part.made.show(stateOf(part, type, id, status, readings), seconds)
      }
    },
    describe: () => {
      const seen = parts
        .filter(({ made }) => made.seen !== '')
        .map(({ shape, part, made }) => `${labelOf(shape, part, type)} ${made.seen}`)
      return [name, seen.join(', ')].filter(Boolean).join(': ')
    },
  }
}

/** Measured now, because the shapes of all parts become one when the equipment is painted. */
function spacesOf(parts: readonly PlacedPart[]): ReadonlyMap<string, Box3> {
  const spaces = new Map<string, Box3>()
  for (const { part, shape, made } of parts) {
    // A gauge or a lamp shows something of a part, but is not where that is.
    if (part === undefined || shape === 'gauge' || shape === 'lamp') continue
    const space = new Box3().setFromObject(made.object)
    if (!space.isEmpty()) spaces.set(part, space.union(spaces.get(part) ?? space))
  }
  return spaces
}

const labelOf = (shape: string, part: string | undefined, { body }: EquipmentType): string => {
  const hasRefrigerant = body.some(({ id, paths }) => id === part && paths['refrigerant'])
  if (shape === 'gauge' && hasRefrigerant) return `${(part ?? '').replaceAll('-', ' ')} gauge`
  if (shape === 'gauge') return 'filter gauge'
  if (shape === 'anemometer') return 'wind cups'
  return (part ?? '').replaceAll('-', ' ')
}

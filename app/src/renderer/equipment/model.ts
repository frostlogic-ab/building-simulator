import { Box3, type Group, type Object3D, Vector3 } from 'three/webgpu'
import type { Equipment, PointId } from '../../shared/api'
import type { Point } from '../scene/geometry'
import { DOORS } from './parts/casing'
import type { Part, PartState, Status } from './parts/part'
import { sensorPlace } from './sensors'
import type { EquipmentType, Shape } from './type'

/** The true state of the building, which the 3D view shows. */
export interface Readings {
  /** The true number of a point now, if it has one. */
  number(point: PointId): number | undefined
  /** Whether a switch or an alarm is on. */
  isOn(point: PointId): boolean
}

/** Where a duct or a pipe joins, and which way it leaves. */
export interface Port {
  at: Point
  towards: Point
}

/** The middle of the way that air or water takes, from where it normally comes to where it goes. */
export interface Way {
  medium: 'air' | 'water'
  route: readonly Point[]
  /** Of the duct or the pipe, or how far from the middle the air is. */
  radius: number
  /** From the middle to the inside of a bend. */
  bend: number
  /** Whether it is inside equipment, where no duct or pipe is around it. */
  isOpen: boolean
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
  readonly sensors: readonly SensorPlace[]
  /** What closes it, if it can be opened. Without that, its inside can be seen. */
  readonly doors: Object3D | undefined
  /** Moves it on to the state in `readings`, so many seconds after the last time. */
  update(readings: Readings, seconds: number): void
  /** What can be seen of its state, in words. */
  describe(): string
}

/** A part in its place. */
export interface PlacedPart extends Shape {
  made: Part
}

/** What a gauge shows at the end of its scale, in Pa. */
const GAUGE_END = 300

/** What moves the part that a shape shows. */
function stateOf(
  { shape, part }: Shape,
  type: EquipmentType,
  id: string,
  status: Status,
  readings: Readings,
): PartState {
  if (part === undefined) return { position: 0, status }
  if (shape === 'gauge') {
    const sensor = type.sensors.find(
      ({ measures }) => typeof measures === 'object' && measures['pressure-drop']?.part === part,
    )
    const pressure = sensor ? readings.number(`${id}/${sensor.id}`) : undefined
    return { position: (pressure ?? 0) / GAUGE_END, status }
  }
  const actuator = type.actuators.find(({ moves }) => moves.includes(part))
  if (!actuator) return { position: 0, status }
  const point = `${id}/${actuator.id}`
  const percent = readings.number(point) ?? (readings.isOn(point) ? 100 : 0)
  return { position: percent / 100, status }
}

function statusOf(id: string, readings: Readings): Status {
  if (readings.isOn(`${id}/frost-alarm`)) return 'frost'
  return readings.isOn(`${id}/running`) ? 'running' : 'stopped'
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
  const ports = Object.fromEntries(
    Object.entries(local).map(([port, { at, towards }]) => [
      port,
      {
        at: tidy(new Vector3(...at).applyMatrix4(object.matrixWorld)),
        towards: tidy(new Vector3(...towards).transformDirection(object.matrixWorld)),
      },
    ]),
  )
  const waysInPlace = Object.fromEntries(
    Object.entries(ways).map(([id, way]) => [
      id,
      {
        ...way,
        route: way.route.map((at) => tidy(new Vector3(...at).applyMatrix4(object.matrixWorld))),
      },
    ]),
  )
  const bounds = new Box3().setFromObject(object)
  return {
    id,
    name,
    object,
    bounds,
    ports,
    ways: waysInPlace,
    sensors: type.sensors.map((sensor) => {
      const at = sensorPlace(sensor, type, parts, local)
      return {
        id: sensor.id,
        at: at
          ? new Vector3(...at).applyMatrix4(object.matrixWorld)
          : bounds.getCenter(new Vector3()),
      }
    }),
    doors: object.getObjectByName(DOORS),
    update: (readings, seconds) => {
      const status = statusOf(id, readings)
      for (const part of parts) {
        part.made.show(stateOf(part, type, id, status, readings), seconds)
      }
    },
    describe: () => {
      const seen = parts
        .filter(({ made }) => made.seen !== '')
        .map(({ shape, part, made }) => `${labelOf(shape, part)} ${made.seen}`)
      return [name, seen.join(', ')].filter(Boolean).join(': ')
    },
  }
}

const labelOf = (shape: string, part: string | undefined): string => {
  if (shape === 'gauge') return 'filter gauge'
  return (part ?? '').replaceAll('-', ' ')
}

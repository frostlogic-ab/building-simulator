import type { PointInfo, PointValues, Value } from '../../../shared/api'
import { type EquipmentType, typeOf } from '../../equipment/type'
import type { Building } from '../../state/building'
import { nameIn } from './words'

/** A point with its values now. */
export interface Point extends PointInfo {
  /** Its name in its equipment, for example `heating-valve`. */
  readonly name: string
  readonly values: PointValues
  /** The id of the sensor that the controller of the equipment compares this setpoint with. */
  readonly holds?: string
}

/** The point list of a piece of equipment. All that the panel says of it comes from here. */
export function pointsOf({ model, points }: Building, equipment: string): Point[] {
  const heldBy = sensorsHeld(typeOf(model, equipment))
  return model.points
    .filter(({ id }) => id.startsWith(`${equipment}/`))
    .map((info) => {
      const name = nameIn(info.id)
      const sensor = heldBy.get(name)
      return {
        ...info,
        name,
        values: points.get(info.id) ?? {},
        ...(sensor !== undefined && { holds: `${equipment}/${sensor}` }),
      }
    })
}

/**
 * The sensor that each setpoint is compared with in the controller. A sensor that several setpoints
 * share belongs to the first of them there: a room unit heats before it cools.
 */
function sensorsHeld(type: EquipmentType | undefined): ReadonlyMap<string, string> {
  const held = new Map<string, string>()
  const taken = new Set<string>()
  for (const { reads } of type?.controller?.functions ?? []) {
    const { setpoint, measured } = reads
    if (setpoint === undefined || measured === undefined || taken.has(measured)) continue
    taken.add(measured)
    held.set(setpoint, measured)
  }
  return held
}

/** What a point says itself. A setpoint has nothing but what is asked for. */
export const reported = ({ values }: Point): Value | undefined =>
  values.measured ?? values.true_value ?? values.commanded

/**
 * The sensor that measures what a setpoint asks for. The controller of the equipment compares the two.
 * Where the app does not know that, such as with a program of the user, the name says it:
 * `supply-air-setpoint` belongs to `supply-air`, and `setpoint` alone to the only sensor with the same
 * unit. When more than one sensor could be meant, there is none.
 */
export function sensorFor(setpoint: Point, points: readonly Point[]): Point | undefined {
  if (setpoint.kind !== 'setpoint' || !setpoint.range) return undefined
  const held = points.find(({ id, kind }) => kind === 'sensor' && id === setpoint.holds)
  if (held) return held
  const named = setpoint.name.split('-').filter((word) => word !== 'setpoint')
  const candidates = points.filter(
    ({ kind, name, range }) =>
      kind === 'sensor' &&
      range?.unit === setpoint.range?.unit &&
      named.every((word) => name.split('-').includes(word)),
  )
  return candidates.length === 1 ? candidates[0] : undefined
}

/** Each sensor that has a setpoint, by the id of the sensor. */
export function setpointsBySensor(points: readonly Point[]): Map<string, Point> {
  const pairs = new Map<string, Point>()
  for (const setpoint of points) {
    const sensor = sensorFor(setpoint, points)
    if (sensor && !pairs.has(sensor.id)) pairs.set(sensor.id, setpoint)
  }
  return pairs
}

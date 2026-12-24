import type { PointId } from '../../../shared/api'
import type { Building } from '../../state/building'
import { formatValue, nameIn, words } from './words'

/** What one of those who wrote to a point asks for, or its default value. */
export interface PriorityRow {
  /** The point and the priority, for example `room-unit-1/setpoint@8`. */
  readonly id: string
  /** From 1 to 16. Nothing for the default value. */
  readonly priority?: number
  readonly who: string
  readonly value: string
  /** Whether it wins over the others. */
  readonly isInForce: boolean
}

/** Who asks for what of one point, the strongest first. */
export interface PointPriorities {
  readonly id: PointId
  readonly name: string
  /** Why none of them counts now. */
  readonly overruled?: string
  readonly rows: readonly PriorityRow[]
}

const OVERRULED = {
  hand: 'In Hand, so none of these counts now',
  protection: 'Held by its protection, so none of these counts now',
}

/**
 * The points of a device that programs on the network can write. It is empty for a device that
 * answers with its own program, and in a recording: neither says who wrote.
 */
export function prioritiesInWords(building: Building, equipment: string): PointPriorities[] {
  return building.model.points.flatMap(({ id, range }) => {
    const priorities = id.startsWith(`${equipment}/`) ? building.priorities.get(id) : undefined
    if (!priorities) return []
    const { decider } = building.points.get(id) ?? {}
    const overruled = decider && decider !== 'auto' ? OVERRULED[decider] : undefined
    const written = priorities.written.map(({ priority, who, value }, index) => ({
      id: `${id}@${String(priority)}`,
      priority,
      who,
      value: formatValue(value, range),
      isInForce: index === 0 && !overruled,
    }))
    const byDefault = {
      id: `${id}@default`,
      who: 'Default value',
      value: formatValue(priorities.default, range),
      isInForce: written.length === 0 && !overruled,
    }
    const rows = [...written, byDefault]
    return [{ id, name: words(nameIn(id)), rows, ...(overruled && { overruled }) }]
  })
}

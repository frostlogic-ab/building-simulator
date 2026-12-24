import type { ActivityEntry, Id, PointId, Value } from '../../../shared/api'
import { type BodyPart, type EquipmentType, TYPES } from '../../equipment/type'
import type { Building } from '../../state/building'

/** Sizes of a piece of equipment that belong together, for example the pressure of both fans. */
export interface SizeGroup {
  readonly name: string
  readonly sizes: readonly Id[]
}

/** What a part is made for, by its type in equipment.json: the size that makes it larger. */
const LARGER: Record<string, { name: string; size: string }> = {
  fan: { name: 'Fan size', size: 'pressure' },
  'heating-coil': { name: 'Heating coil size', size: 'power' },
}

const typeOf = ({ model }: Building, equipment: Id): EquipmentType | undefined =>
  TYPES[model.equipment.find(({ id }) => id === equipment)?.type ?? '']

const partsOf = (type: EquipmentType | undefined, part: string): BodyPart[] =>
  type?.body.filter((it) => it.type === part) ?? []

/** The parts of a piece of equipment that can be made larger or smaller. */
export function sizeGroups(building: Building, equipment: Id): SizeGroup[] {
  const type = typeOf(building, equipment)
  return Object.entries(LARGER).flatMap(([part, { name, size }]) => {
    const sizes = partsOf(type, part).flatMap(({ sizes }) => sizes[size]?.size ?? [])
    return sizes.length > 0 ? [{ name, sizes: [...new Set(sizes)] }] : []
  })
}

/** The actuators that move the parts of a type, for example both fans of a unit. */
export function moversOf(building: Building, equipment: Id, part: string): PointId[] {
  const type = typeOf(building, equipment)
  const parts = new Set(partsOf(type, part).map(({ id }) => id))
  const movers = type?.actuators.filter(({ moves }) => moves.some((it) => parts.has(it))) ?? []
  return movers.map(({ id }): PointId => `${equipment}/${id}`)
}

/**
 * What a size was when the building started. The activity list has every change since then, so this
 * is also right for a page that was opened later.
 */
export function sizeAtStart(building: Building, equipment: Id, size: Id): number | undefined {
  const first = building.activity.find(
    (it) => it.change === 'size' && it.equipment === equipment && it.size === size,
  )
  const now = building.model.equipment.find(({ id }) => id === equipment)?.sizes?.[size]?.value
  const value = first?.change === 'size' ? first.old : now
  return typeof value === 'number' && value !== 0 ? value : undefined
}

/** How large a size is, in percent of what it was when the building started. */
export function percentOf(
  building: Building,
  equipment: Id,
  size: Id,
  value: Value | undefined,
): number | undefined {
  const start = sizeAtStart(building, equipment, size)
  if (start === undefined || typeof value !== 'number') return undefined
  return Math.round((value / start) * 1000) / 10
}

/** Several entries of the activity list that one change made. */
export interface OneChange {
  readonly count: number
  readonly equipment: Id
  readonly name: string
  readonly old: Value
  readonly new: Value
}

/**
 * What the entries that end at `last` say together, when one change made them: both fans got
 * another size, or were put in Hand. Gives nothing when the entry stands alone.
 */
export function changeOfGroup(building: Building, last: number): OneChange | undefined {
  const entry = building.activity[last]
  const found = entry && memberOf(building, entry)
  if (!entry || !found) return undefined
  const { members } = found
  const entries = building.activity.slice(Math.max(0, last + 1 - members.length), last + 1)
  const ids = entries.map((it) => {
    const other = memberOf(building, it)
    const isSame =
      other?.old === found.old &&
      other.new === found.new &&
      it.change === entry.change &&
      it.time === entry.time &&
      it.who === entry.who &&
      it.undo === entry.undo
    return isSame ? other.id : undefined
  })
  if (!members.every((id) => ids.includes(id))) return undefined
  return {
    count: members.length,
    equipment: found.equipment,
    name: found.name,
    old: found.old,
    new: found.new,
  }
}

interface Member extends Omit<OneChange, 'count'> {
  /** The size or the point that the entry is about, and all that belong to it. */
  readonly id: string
  readonly members: readonly string[]
}

function memberOf(building: Building, entry: ActivityEntry): Member | undefined {
  if (entry.change === 'size') {
    const { equipment, size } = entry
    const group = sizeGroups(building, equipment).find(({ sizes }) => sizes.includes(size))
    const old = percentOf(building, equipment, size, entry.old)
    const now = percentOf(building, equipment, size, entry.new)
    if (!group || old === undefined || now === undefined) return undefined
    return { id: size, members: group.sizes, equipment, name: group.name, old, new: now }
  }
  if (entry.change !== 'hand' && entry.change !== 'auto') return undefined
  const { point } = entry
  const equipment = point.slice(0, point.indexOf('/'))
  const members = moversOf(building, equipment, 'fan')
  if (!members.includes(point)) return undefined
  return { id: point, members, equipment, name: 'Fan speed', old: entry.old, new: entry.new }
}

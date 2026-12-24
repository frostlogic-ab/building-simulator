import type { Model } from '../../shared/api'
import { type Described, type EquipmentType, ownTypesIn } from './type'

/** What the panel to add equipment says of a type in the `equipment/` folder. */
export interface LibraryItem {
  /** The name of its folder. */
  readonly id: string
  readonly name: string
  /** What it is made for, in a few words. */
  readonly summary: string
  /** Why it cannot be placed yet. Empty when it can. */
  readonly obstacle: string
  readonly type: EquipmentType
}

const files = import.meta.glob<Described>('../../../../equipment/*/equipment.json', {
  eager: true,
  import: 'default',
})

/** What must be connected before it works, by the name of the medium. */
const JOINED_BY: Partial<Record<string, string>> = { air: 'ducts', water: 'pipes' }

/** The types that a person can take from the library, in the order of their names. */
export function placeableIn(types: Readonly<Partial<Record<string, Described>>>): LibraryItem[] {
  return Object.entries(types)
    .flatMap(([id, type]) => (type?.placeable ? [{ id, type }] : []))
    .map(({ id, type }) => ({
      id,
      name: type.name,
      summary: summaryOf(type),
      obstacle: obstacleOf(type),
      type,
    }))
    .sort((a, b) => a.name.localeCompare(b.name))
}

/** Its first size, which says how large it is, and whether it has a thermostat. */
function summaryOf({ sizes, settings, defaults }: Described): string {
  const size = defaults?.sizes?.[sizes[0]?.id ?? '']
  const large = size ? `${String(size.value)} ${size.unit ?? ''}`.trimEnd() : ''
  const hasThermostat = settings.some(({ id }) => id === 'setpoint')
  return [large, hasThermostat ? 'thermostat' : ''].filter(Boolean).join(', ')
}

function obstacleOf({ connections, needs_room: needsRoom }: Described): string {
  const open = connections.find(({ required = true, medium }) => required && JOINED_BY[medium])
  const joint = open && JOINED_BY[open.medium]
  if (joint) return `Needs ${joint}, which cannot be added here yet`
  // Only the floors of rooms can be chosen.
  return needsRoom ? '' : 'Stands outside the rooms, where nothing can be placed yet'
}

const BUILT_IN: Readonly<Partial<Record<string, Described>>> = Object.fromEntries(
  Object.entries(files).map(([path, type]) => [path.split('/').at(-2) ?? path, type]),
)

export const LIBRARY: readonly LibraryItem[] = placeableIn(BUILT_IN)

/** What is known of a type, also when the 3D view cannot show it yet. */
export const describedIn = (
  model: Pick<Model, 'own_equipment_types'>,
  type: string,
): Described | undefined => BUILT_IN[type] ?? ownTypesIn(model)[type]

/** What the user has made, and can place in this building. */
export const ownLibrary = (model: Pick<Model, 'own_equipment_types'>): LibraryItem[] =>
  placeableIn(ownTypesIn(model))

export const inLibrary = (
  model: Pick<Model, 'own_equipment_types'>,
  id: string,
): LibraryItem | undefined => [...LIBRARY, ...ownLibrary(model)].find((item) => item.id === id)

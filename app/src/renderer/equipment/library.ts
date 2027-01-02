import type { Model } from '../../shared/api'
import { type Described, ownTypesIn, type Version } from './type'

/** What the panel to add equipment says of a type in the `equipment/` folder. */
export interface LibraryItem {
  /** The name of its folder. */
  readonly id: string
  readonly name: string
  /** Which one of its type it is, when that has several. */
  readonly version?: Version
  /** How large it is, in a few words. */
  readonly summary: string
  /** What must be connected before it does anything, such as "heating supply". */
  readonly needs: readonly string[]
  /** The heading that it stands under. */
  readonly group: string
  /** Why it cannot be placed yet. Empty when it can. */
  readonly obstacle: string
  readonly type: Described
}

const files = import.meta.glob<Described>('../../../../equipment/*/equipment.json', {
  eager: true,
  import: 'default',
})

/**
 * The headings of the library, each with the parts, or the shape, that a type under it has. The first
 * that fits counts, by its shape before its parts.
 */
const GROUPS: readonly { name: string; parts?: readonly string[]; shape?: string }[] = [
  {
    name: 'Heating',
    parts: [
      'radiator',
      'ceiling-panel',
      'electric-heater',
      'heat-source',
      'district-heating',
      'plate-heat-exchanger',
    ],
  },
  {
    name: 'Tap water',
    parts: ['tap', 'water-main'],
  },
  { name: 'Refrigerated cabinets', parts: ['display-case'] },
  {
    name: 'Cooling and heat pumps',
    parts: [
      'chilled-beam',
      'cooling-coil',
      'compressor',
      'expansion-valve',
      'air-evaporator',
      'air-condenser',
      'water-evaporator',
      'water-condenser',
    ],
  },
  {
    name: 'Ventilation',
    parts: ['fan', 'damper', 'filter', 'heat-recovery-wheel', 'heating-coil', 'cloth-duct'],
  },
  {
    name: 'Pipes and valves',
    parts: ['pump', 'control-valve', 'shut-off-valve', 'balancing-valve'],
  },
  { name: 'Servers', shape: 'server-rack' },
]
const [SENSORS, OTHER] = ['Sensors', 'Other']

/**
 * What a person can take from the library, in the order of the names. A type with versions is there
 * once for each of them, in the order of its file.
 */
export function placeableIn(types: Readonly<Partial<Record<string, Described>>>): LibraryItem[] {
  return Object.entries(types)
    .flatMap(([id, type]) => (type?.placeable ? [{ id, type }] : []))
    .flatMap(({ id, type }) =>
      (type.versions ?? [undefined]).map((version) => ({ id, type, version })),
    )
    .map(({ id, type, version }) => ({
      id,
      name: type.name,
      ...(version && { version }),
      summary: version?.name ?? summaryOf(type),
      needs: type.connections
        .filter(({ required = true }) => required)
        .map(({ id }) => id.replaceAll('-', ' ')),
      group: groupOf(type),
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

/** Only the floors of rooms can be chosen. */
const obstacleOf = ({ needs_room: needsRoom }: Described): string =>
  needsRoom ? '' : 'Stands outside the rooms, where nothing can be placed yet'

function groupOf({ body, look, sensors }: Described): string {
  const group =
    GROUPS.find(({ shape }) => look.shapes.some((it) => it.shape === shape)) ??
    GROUPS.find(({ parts }) => body.some(({ type }) => parts?.includes(type)))
  return group?.name ?? (body.length === 0 && sensors.length > 0 ? SENSORS : OTHER)
}

/** The headings of these items in their order, each with what stands under it. */
export function inGroups(
  items: readonly LibraryItem[],
): { name: string; items: readonly LibraryItem[] }[] {
  return [...GROUPS.map(({ name }) => name), SENSORS, OTHER]
    .map((name) => ({ name, items: items.filter(({ group }) => group === name) }))
    .filter((group) => group.items.length > 0)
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
  version?: string,
): LibraryItem | undefined =>
  [...LIBRARY, ...ownLibrary(model)].find(
    (item) => item.id === id && (version === undefined || item.version?.id === version),
  )

/** The first of each type, for who chooses a type and then its sizes. */
export const oneOfEach = (items: readonly LibraryItem[]): LibraryItem[] =>
  items.filter(({ id }, index) => items.findIndex((it) => it.id === id) === index)

import ahu from '../../../../equipment/ahu/equipment.json'
import districtHeating from '../../../../equipment/district-heating/equipment.json'
import substation from '../../../../equipment/district-heating-substation/equipment.json'
import electricHeater from '../../../../equipment/electric-heater/equipment.json'
import heatSource from '../../../../equipment/heat-source/equipment.json'
import radiator from '../../../../equipment/radiator/equipment.json'
import roomUnit from '../../../../equipment/room-unit/equipment.json'
import shutOffValve from '../../../../equipment/shut-off-valve/equipment.json'
import weatherStation from '../../../../equipment/weather-station/equipment.json'
import type { Equipment, Model, Position } from '../../shared/api'

/** Where a size of a part comes from: the equipment, one of its settings, or always the same. */
interface SizeSource {
  size?: string
  setting?: string
  value?: number
}

export interface BodyPart {
  id: string
  type: string
  paths: Partial<Record<string, { from: string; to: string }>>
  sizes: Partial<Record<string, SizeSource>>
}

export interface Shape {
  /** The name of a part in `parts/index.ts`. */
  shape: string
  /** The part of the body that it shows. */
  part?: string
  /** Its middle, from the middle of the underside of the equipment. */
  position: Position
}

/** A place where something can be connected. */
export interface Port {
  id: string
  medium: string
  direction: string
  /** Whether the equipment does nothing until something is connected here. It does without this. */
  required?: boolean
  /** The line of the building that it belongs on, such as `heating-supply`. */
  line?: string
}

/** What the 3D view uses of an equipment.json. */
export interface EquipmentType {
  name: string
  /** Whether a person can take it from the library and place it. */
  placeable?: boolean
  /** Whether it stands in a room. A weather station, for example, does not. */
  needs_room?: boolean
  sizes: { id: string; kind: { number?: { unit: string; min: number; max: number } } }[]
  connections: Port[]
  body: BodyPart[]
  sensors: {
    id: string
    measures: string | Partial<Record<string, { part?: string; place?: string }>>
    accuracy: { rounding: number }
  }[]
  actuators: { id: string; moves: string[]; by: { motor?: object; hand?: object } }[]
  look: {
    size: { width_m: number; depth_m: number; height_m: number }
    /** How high it hangs when it is placed. It stands on the floor without this. */
    above_floor_m?: number
    shapes: Shape[]
  }
}

/** The built-in types that the 3D view can show, by id. */
export const TYPES: Partial<Record<string, EquipmentType>> = {
  ahu,
  'district-heating': districtHeating,
  'district-heating-substation': substation,
  'electric-heater': electricHeater,
  'heat-source': heatSource,
  radiator,
  'room-unit': roomUnit,
  'shut-off-valve': shutOffValve,
  'weather-station': weatherStation,
}

/** The part of an equipment.json that only the library and the types of the user need. */
export interface Described extends EquipmentType {
  defaults?: { sizes?: Partial<Record<string, { value: number | boolean; unit?: string }>> }
  settings: { id: string }[]
}

type OwnTypes = Pick<Model, 'own_equipment_types'>
type Texts = NonNullable<Model['own_equipment_types']>
const read = new WeakMap<Texts, Partial<Record<string, Described>>>()

/**
 * The user's own types in a building, by id. The core has read the same files and found no mistakes in
 * them.
 */
export function ownTypesIn({
  own_equipment_types: texts,
}: OwnTypes): Partial<Record<string, Described>> {
  if (!texts) return {}
  const known = read.get(texts)
  if (known) return known
  const types = Object.fromEntries(
    Object.entries(texts).map(([id, text]) => [id, JSON.parse(text) as Described]),
  )
  read.set(texts, types)
  return types
}

/** The type with this id in a building: one that is built in, or one of the user's own. */
export const typeIn = (model: OwnTypes, id: string | undefined): EquipmentType | undefined =>
  TYPES[id ?? ''] ?? ownTypesIn(model)[id ?? '']

/** The type of a piece of equipment in a building. */
export const typeOf = (
  model: OwnTypes & Pick<Model, 'equipment'>,
  equipment: string | null,
): EquipmentType | undefined =>
  typeIn(model, model.equipment.find(({ id }) => id === equipment)?.type)

/** The ports of a piece of equipment that must be connected before it does anything. */
export function openPorts(
  model: OwnTypes & Pick<Model, 'equipment' | 'connections'>,
  equipment: string,
): Port[] {
  const ports = typeOf(model, equipment)?.connections ?? []
  return ports.filter(
    ({ id, required = true }) =>
      required &&
      !model.connections.some(({ from, to }) =>
        [from, to].some((end) => end.id === equipment && end.port === id),
      ),
  )
}

/** The sizes of one part of the body in this piece of equipment. Only numbers are given. */
export function sizesOf(part: BodyPart, equipment: Equipment): Record<string, number> {
  const sizes: Record<string, number> = {}
  for (const [id, source] of Object.entries(part.sizes)) {
    const value =
      source?.value ??
      equipment.sizes?.[source?.size ?? '']?.value ??
      equipment.settings?.[source?.setting ?? '']?.value
    if (typeof value === 'number') sizes[id] = value
  }
  return sizes
}

export const isMovedByHand = (type: EquipmentType, part: string | undefined): boolean =>
  type.actuators.some(({ moves, by }) => by.hand && moves.includes(part ?? ''))

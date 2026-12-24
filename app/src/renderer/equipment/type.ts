import ahu from '../../../../equipment/ahu/equipment.json'
import electricHeater from '../../../../equipment/electric-heater/equipment.json'
import heatSource from '../../../../equipment/heat-source/equipment.json'
import roomUnit from '../../../../equipment/room-unit/equipment.json'
import shutOffValve from '../../../../equipment/shut-off-valve/equipment.json'
import weatherStation from '../../../../equipment/weather-station/equipment.json'
import type { Equipment, Position } from '../../shared/api'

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

/** What the 3D view uses of an equipment.json. */
export interface EquipmentType {
  /** Whether a person can take it from the library and place it. */
  placeable?: boolean
  /** Whether it stands in a room. A weather station, for example, does not. */
  needs_room?: boolean
  sizes: { id: string; kind: { number?: { unit: string; min: number; max: number } } }[]
  connections: { id: string; medium: string; direction: string; required?: boolean }[]
  body: BodyPart[]
  sensors: {
    id: string
    measures: string | Partial<Record<string, { part?: string; place?: string }>>
    accuracy: { rounding: number }
  }[]
  actuators: { id: string; moves: string[]; by: { motor?: object; hand?: object } }[]
  look: {
    size: { width_m: number; depth_m: number; height_m: number }
    shapes: Shape[]
  }
}

/** The built-in types that the 3D view can show, by id. */
export const TYPES: Partial<Record<string, EquipmentType>> = {
  ahu,
  'electric-heater': electricHeater,
  'heat-source': heatSource,
  'room-unit': roomUnit,
  'shut-off-valve': shutOffValve,
  'weather-station': weatherStation,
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

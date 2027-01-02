import ahu from '../../../../equipment/ahu/equipment.json'
import boreholeField from '../../../../equipment/borehole-field/equipment.json'
import bufferTank from '../../../../equipment/buffer-tank/equipment.json'
import ceilingPanel from '../../../../equipment/ceiling-panel/equipment.json'
import ceilingCooler from '../../../../equipment/ceiling-cooler/equipment.json'
import chilledCabinet from '../../../../equipment/chilled-cabinet/equipment.json'
import chilledBeam from '../../../../equipment/chilled-beam/equipment.json'
import chiller from '../../../../equipment/chiller/equipment.json'
import coldWaterPump from '../../../../equipment/cold-water-pump/equipment.json'
import clothDuct from '../../../../equipment/cloth-duct/equipment.json'
import co2Plant from '../../../../equipment/co2-plant/equipment.json'
import deliCounter from '../../../../equipment/deli-counter/equipment.json'
import freezerIsland from '../../../../equipment/freezer-island/equipment.json'
import plugInCabinet from '../../../../equipment/plug-in-cabinet/equipment.json'
import tallFreezer from '../../../../equipment/tall-freezer/equipment.json'
import districtHeating from '../../../../equipment/district-heating/equipment.json'
import substation from '../../../../equipment/district-heating-substation/equipment.json'
import dryCooler from '../../../../equipment/dry-cooler/equipment.json'
import electricHeater from '../../../../equipment/electric-heater/equipment.json'
import electricitySupply from '../../../../equipment/electricity-supply/equipment.json'
import energyMeter from '../../../../equipment/energy-meter/equipment.json'
import entrance from '../../../../equipment/entrance/equipment.json'
import floorBoard from '../../../../equipment/floor-board/equipment.json'
import evaporator from '../../../../equipment/evaporator/equipment.json'
import gasCooler from '../../../../equipment/gas-cooler/equipment.json'
import heatSource from '../../../../equipment/heat-source/equipment.json'
import hotWaterStation from '../../../../equipment/hot-water-station/equipment.json'
import modbusGateway from '../../../../equipment/modbus-gateway/equipment.json'
import lighting from '../../../../equipment/lighting/equipment.json'
import mainSwitchboard from '../../../../equipment/main-switchboard/equipment.json'
import radiator from '../../../../equipment/radiator/equipment.json'
import refrigerationPlant from '../../../../equipment/refrigeration-plant/equipment.json'
import roomCooler from '../../../../equipment/room-cooler/equipment.json'
import roomUnit from '../../../../equipment/room-unit/equipment.json'
import serverRack from '../../../../equipment/server-rack/equipment.json'
import shutOffValve from '../../../../equipment/shut-off-valve/equipment.json'
import tap from '../../../../equipment/tap/equipment.json'
import vavDamper from '../../../../equipment/vav-damper/equipment.json'
import vavExtractDamper from '../../../../equipment/vav-extract-damper/equipment.json'
import waterMain from '../../../../equipment/water-main/equipment.json'
import sockets from '../../../../equipment/sockets/equipment.json'
import weatherStation from '../../../../equipment/weather-station/equipment.json'
import type { End, Equipment, Model, Position } from '../../shared/api'

/** Where a size of a part comes from: the equipment, one of its settings, or always the same. */
interface SizeSource {
  size?: string
  setting?: string
  value?: number
  /** The size or the setting is multiplied by this, such as so many doors for each metre. */
  times?: number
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

/** One step of a tour through some of the parts. */
export interface TourStep {
  title: string
  /** With the points of the equipment in braces, such as `{supply-air}`. */
  text: string
  duration_s: number
  /** The parts of the body that the camera goes to. */
  parts: string[]
  /** From which side it looks at them, as seen by someone in front of the equipment. */
  from: { right: number; up: number; front: number }
  /** How much of what is around them is in the picture too. */
  around_m?: number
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
  /** Whether it can also be put in a room when it does not need one. */
  can_stand_in_room?: boolean
  sizes: {
    id: string
    kind: { number?: { unit: string; min: number; max: number; states?: string[] } }
  }[]
  settings: { id: string; kind: string | { number?: { unit: string; min: number; max: number } } }[]
  connections: Port[]
  /** Where it takes the electricity that it needs. It needs none without this. */
  power?: { from: string; phases: string }
  body: BodyPart[]
  /** Its logic, with what each function calls the points that it reads. A program of the user has none. */
  controller?: { functions?: { reads: Partial<Record<string, string>> }[] }
  sensors: {
    id: string
    measures:
      | string
      | Partial<
          Record<string, { part?: string; place?: string; id?: string; height_percent?: number }>
        >
    accuracy: { rounding: number }
    range?: { unit: string; min: number; max: number }
  }[]
  actuators: {
    id: string
    moves: string[]
    by: { motor?: { travel_time_s: number; follows_room?: string }; hand?: object }
  }[]
  look: {
    size: { width_m: number; depth_m: number; height_m: number }
    /** How high it hangs when it is placed. It stands on the floor without this. */
    above_floor_m?: number
    /** How far below the ceiling its top hangs. The height of its room then decides where it is. */
    below_ceiling_m?: number
    /** The size that is its width, in metres. `size` has the width of a new one. */
    width_from?: string
    shapes: Shape[]
  }
  /** Says how it works, part by part. */
  tour?: TourStep[]
}

/** The built-in types that the 3D view can show, by id. */
export const TYPES: Partial<Record<string, EquipmentType>> = {
  ahu,
  'borehole-field': boreholeField,
  'buffer-tank': bufferTank,
  'ceiling-cooler': ceilingCooler,
  'ceiling-panel': ceilingPanel,
  'chilled-beam': chilledBeam,
  'chilled-cabinet': chilledCabinet,
  chiller,
  'cold-water-pump': coldWaterPump,
  'cloth-duct': clothDuct,
  'co2-plant': co2Plant,
  'deli-counter': deliCounter,
  'district-heating': districtHeating,
  'district-heating-substation': substation,
  'dry-cooler': dryCooler,
  'electric-heater': electricHeater,
  'electricity-supply': electricitySupply,
  'energy-meter': energyMeter,
  entrance,
  'floor-board': floorBoard,
  evaporator,
  'freezer-island': freezerIsland,
  'gas-cooler': gasCooler,
  'heat-source': heatSource,
  'hot-water-station': hotWaterStation,
  'modbus-gateway': modbusGateway,
  lighting,
  'main-switchboard': mainSwitchboard,
  'plug-in-cabinet': plugInCabinet,
  radiator,
  'refrigeration-plant': refrigerationPlant,
  'room-cooler': roomCooler,
  'room-unit': roomUnit,
  'server-rack': serverRack,
  'shut-off-valve': shutOffValve,
  tap,
  'vav-damper': vavDamper,
  'vav-extract-damper': vavExtractDamper,
  'water-main': waterMain,
  sockets,
  'tall-freezer': tallFreezer,
  'weather-station': weatherStation,
}

/** Equipment of a type as the user can take it from the library. */
export interface Version {
  id: string
  name: string
  /** Those that are not here are the defaults of the type. */
  sizes?: Equipment['sizes']
  settings?: Equipment['settings']
}

/** The part of an equipment.json that only the library and the types of the user need. */
export interface Described extends EquipmentType {
  /** Ready-made ones, such as one for each length. */
  versions?: Version[]
  defaults?: { sizes?: Partial<Record<string, { value: number | boolean; unit?: string }>> }
}

/** Whether a person can put it in a room. Only the floors of rooms can be chosen. */
export const fitsRoom = ({
  needs_room: needsRoom = false,
  can_stand_in_room: canStand = false,
}: Pick<EquipmentType, 'needs_room' | 'can_stand_in_room'>): boolean => needsRoom || canStand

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

type Joined = OwnTypes & Pick<Model, 'equipment' | 'connections'>

/** The ports that a piece of equipment does nothing without. */
const neededPorts = (model: Joined, equipment: string): Port[] =>
  (typeOf(model, equipment)?.connections ?? []).filter(({ required = true }) => required)

/** The ids of what is connected to a port. */
const othersAt = ({ connections }: Joined, equipment: string, port: string): string[] =>
  connections.flatMap(({ from, to }) => {
    if (from.id === equipment && from.port === port) return [to.id]
    return to.id === equipment && to.port === port ? [from.id] : []
  })

/** The ports of a piece of equipment that must be connected before it does anything. */
export const openPorts = (model: Joined, equipment: string): Port[] =>
  neededPorts(model, equipment).filter(({ id }) => othersAt(model, equipment, id).length === 0)

/** Whether a port of a piece of equipment is connected to `end`. */
export const isConnectedTo = (
  { connections }: Pick<Model, 'connections'>,
  equipment: string,
  port: string,
  end: End,
): boolean => {
  const isPort = (it: End) => it.id === equipment && it.port === port
  const isEnd = (it: End) => it.id === end.id && it.port === end.port
  return connections.some(
    ({ from, to }) => (isPort(from) && isEnd(to)) || (isPort(to) && isEnd(from)),
  )
}

const waiting = new WeakMap<Joined, ReadonlySet<string>>()

/**
 * The equipment that does nothing: what has an open port, and what is connected only to such
 * equipment. The core leaves out the same, in `Building::at_work`.
 */
function waitingIn(model: Joined): ReadonlySet<string> {
  const known = waiting.get(model)
  if (known) return known
  const found = new Set<string>()
  let before = -1
  while (found.size > before) {
    before = found.size
    for (const { id } of model.equipment) {
      const ports = neededPorts(model, id).map((port) => othersAt(model, id, port.id))
      if (ports.some((others) => others.every((it) => found.has(it)))) found.add(id)
    }
  }
  waiting.set(model, found)
  return found
}

/**
 * The equipment with open ports that keeps this piece of equipment from working, by its ids. That can
 * be the equipment itself. Empty when it works.
 */
export function waitsFor(model: Joined, equipment: string): string[] {
  const all = waitingIn(model)
  if (!all.has(equipment)) return []
  const seen = new Set([equipment])
  // What is added to a set while it is read is read too.
  for (const id of seen) {
    for (const port of neededPorts(model, id)) {
      const others = othersAt(model, id, port.id)
      if (others.every((it) => all.has(it))) for (const it of others) seen.add(it)
    }
  }
  return [...seen].filter((id) => openPorts(model, id).length > 0)
}

/** The type with the width that this piece of equipment has, when one of its sizes decides that. */
export function asWideAs<Type extends Pick<EquipmentType, 'look'>>(
  type: Type,
  { sizes }: Pick<Equipment, 'sizes'>,
): Type {
  const { size, width_from: from } = type.look
  const width = from === undefined ? undefined : sizes?.[from]?.value
  if (typeof width !== 'number') return type
  return { ...type, look: { ...type.look, size: { ...size, width_m: width } } }
}

/** The sizes of one part of the body in this piece of equipment. Only numbers are given. */
export function sizesOf(part: BodyPart, equipment: Equipment): Record<string, number> {
  const sizes: Record<string, number> = {}
  for (const [id, source] of Object.entries(part.sizes)) {
    const value =
      source?.value ??
      equipment.sizes?.[source?.size ?? '']?.value ??
      equipment.settings?.[source?.setting ?? '']?.value
    if (typeof value === 'number') sizes[id] = value * (source?.times ?? 1)
  }
  return sizes
}

/** The boreholes of it, which are outside of the building. */
export const boreholesOf = ({ body }: Pick<EquipmentType, 'body'>): BodyPart | undefined =>
  body.find(({ type }) => type === 'boreholes')

/** Whether it is full of servers, which turn all their electricity into heat. */
export const isServerRack = ({ look }: Pick<EquipmentType, 'look'>): boolean =>
  look.shapes.some(({ shape }) => shape === 'server-rack')

/** Whether refrigerant boils or condenses in it, or waits there. */
export const hasRefrigerant = (type: Pick<EquipmentType, 'body'> | undefined): boolean =>
  type?.body.some(({ paths }) => paths['refrigerant']) === true

/** Whether it stands in the open and gives the heat of water to the air, with fans of its own. */
export const isDryCooler = ({ body, connections, look }: EquipmentType): boolean =>
  body.some(({ type }) => type === 'heating-coil') &&
  body.every(({ type }) => type === 'heating-coil' || type === 'fan') &&
  look.shapes.some(({ shape }) => shape === 'axial-fan') &&
  connections.filter(({ medium }) => medium === 'air').length === 2

export const isMovedByHand = (type: EquipmentType, part: string | undefined): boolean =>
  type.actuators.some(({ moves, by }) => by.hand && moves.includes(part ?? ''))

/**
 * Whether it compresses refrigerant for evaporators elsewhere, in two steps, and gives the heat to a cooler
 * that stands somewhere else too.
 */
export const isCo2Plant = ({ body }: Pick<EquipmentType, 'body'>): boolean =>
  body.filter(({ type }) => type === 'compressor').length > 2 &&
  body.filter(({ type }) => type === 'receiver').length === 1 &&
  body.every(({ type }) => !/-(condenser|evaporator)$/.test(type))

/** Whether it stands outdoors and gives the heat of refrigerant from elsewhere to the air. */
export const isGasCooler = ({
  body,
  connections,
}: Pick<EquipmentType, 'body' | 'connections'>): boolean =>
  body.some(({ type }) => type === 'air-condenser') &&
  body.every(({ type }) => type === 'air-condenser' || type === 'fan') &&
  connections.filter(({ medium }) => medium === 'refrigerant').length === 2

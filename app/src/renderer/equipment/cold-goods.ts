import type { Equipment, Model } from '../../shared/api'
import { type BodyPart, type EquipmentType, sizesOf, typeIn } from './type'

/** The warmest that goods may be, in °C. */
export interface GoodsLimits {
  readonly atMost: number
  /** For a short time, while the coil defrosts. */
  readonly atMostInDefrost: number
}

/**
 * The limits of each kind of goods, by its number in the size `goods` of a cabinet. They are those of
 * `GoodsKind::limits` in core/src/physics/goods.rs, and a test compares the two.
 */
export const GOODS_LIMITS: readonly GoodsLimits[] = [
  { atMost: 2, atMostInDefrost: 2 },
  { atMost: 4, atMostInDefrost: 4 },
  { atMost: 8, atMostInDefrost: 8 },
  { atMost: -18, atMostInDefrost: -15 },
]

/** The same numbers, by what they stand for. */
export const KINDS = { fish: 1, meat: 2, dairy: 3, frozen: 4 } as const

/** The part of a cabinet that has the goods in it. Nothing else has one. */
export const caseOf = ({ body }: Pick<EquipmentType, 'body'>): BodyPart | undefined =>
  body.find(({ type }) => type === 'display-case')

/** Whether it keeps food cold behind a front that customers open or reach through. */
export const isCabinet = (type: Pick<EquipmentType, 'body'>): boolean => caseOf(type) !== undefined

/**
 * Whether it keeps goods cold and defrosts by itself: a cabinet, or the cooler of a cold room with
 * goods in it.
 */
export const keepsGoods = (type: EquipmentType | undefined): boolean =>
  type?.sensors.some(
    ({ measures }) =>
      measures === 'goods-temperature' ||
      (typeof measures === 'object' && measures['case-goods-temperature'] !== undefined),
  ) === true && type.body.some((part) => part.type === 'air-evaporator')

/** Lower than this, one looks into a cabinet from above, and lower than the other, over it. In metres. */
const [ISLAND, COUNTER] = [1.05, 1.7]

/** What kind of cabinet it is. Its height tells, and no name does. */
export function formOf(height: number): 'island' | 'counter' | 'tall' {
  if (height < ISLAND) return 'island'
  return height < COUNTER ? 'counter' : 'tall'
}

/** A front without doors or lids has this number in the size `front`. */
const WITHOUT_DOORS = 2

/** Whether it has doors or lids now, which can be taken off some cabinets. */
export function hasDoors(type: EquipmentType, equipment: Equipment): boolean {
  const part = caseOf(type)
  return part !== undefined && sizesOf(part, equipment)['front'] !== WITHOUT_DOORS
}

/** What the goods in a cabinet may be. */
export function caseLimits(type: EquipmentType, equipment: Equipment): GoodsLimits | undefined {
  const part = caseOf(type)
  return part && GOODS_LIMITS[(sizesOf(part, equipment)['goods'] ?? 0) - 1]
}

/** What the goods in it may be: those of a cabinet, or those of the cold room that it cools. */
export function limitsOf(
  model: Pick<Model, 'rooms' | 'own_equipment_types'>,
  equipment: Equipment,
): GoodsLimits | undefined {
  const type = typeIn(model, equipment.type)
  if (type && isCabinet(type)) return caseLimits(type, equipment)
  const goods = model.rooms.find(({ id }) => id === equipment.room)?.goods
  if (!goods) return undefined
  const { at_most_c: atMost, at_most_in_defrost_c: inDefrost } = goods
  return { atMost, atMostInDefrost: inDefrost ?? atMost }
}

/** The numbers of the status `defrost`. */
export const DEFROST = { none: 1, melting: 2, dripping: 3, chilling: 4 } as const

/** How a cabinet is, for its lamp and for the panels. */
export type CabinetState =
  'no-power' | 'off' | 'off-too-warm' | 'defrosting' | 'too-warm' | 'cooling'

/** What tells how a cabinet is: what its points say. */
export interface CabinetPoints {
  readonly hasPower: boolean
  readonly isOn: boolean
  /** The status `defrost`. */
  readonly defrost: number
  /** °C. */
  readonly goods: number | undefined
}

export const isDefrosting = (defrost: number): boolean => Math.round(defrost) > DEFROST.none

/** What the goods may be now, in °C. During a defrost some of them may be warmer. */
export const limitNow = ({ atMost, atMostInDefrost }: GoodsLimits, defrost: number): number =>
  isDefrosting(defrost) ? atMostInDefrost : atMost

export function stateOfCabinet(
  { hasPower, isOn, defrost, goods }: CabinetPoints,
  limits: GoodsLimits | undefined,
): CabinetState {
  const isTooWarm = goods !== undefined && !!limits && goods > limitNow(limits, defrost)
  if (!hasPower) return 'no-power'
  if (!isOn) return isTooWarm ? 'off-too-warm' : 'off'
  if (isTooWarm) return 'too-warm'
  return isDefrosting(defrost) ? 'defrosting' : 'cooling'
}

/**
 * The colour of the lamp on a cabinet. From the 3D design, and changed so that they differ in
 * brightness too: see the test that simulates colour blindness.
 */
export const LAMPS: Readonly<Record<CabinetState, string>> = {
  'no-power': '#111111',
  off: '#ffb020',
  'off-too-warm': '#e0201a',
  'too-warm': '#e0201a',
  defrosting: '#3f8fff',
  cooling: '#62ffb8',
}

/** The same in words, for those who cannot see it. */
export const LAMP_WORDS: Readonly<Record<CabinetState, string>> = {
  'no-power': 'dark',
  off: 'amber, off',
  'off-too-warm': 'red, too warm',
  'too-warm': 'red, too warm',
  defrosting: 'blue, defrosting',
  cooling: 'green, cooling',
}

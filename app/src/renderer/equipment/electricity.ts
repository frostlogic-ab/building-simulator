import type { ElectricFlow, End, Equipment, Model, PointId } from '../../shared/api'
import type { Building } from '../state/building'
import { type EquipmentType, typeIn, typeOf } from './type'

/** Between a phase and neutral, in V. With less than this, nothing works. */
const LIVE = 100

/** A breaker in a piece of equipment, with the two places that it joins. */
export interface Breaker {
  /** Its part of the body. */
  readonly id: string
  /** Where its handle stands: on or off. */
  readonly point: PointId
  /** On the side of the supply. */
  readonly from: string
  readonly to: string
  /** Whether all others in the equipment are behind it. */
  readonly isMain: boolean
}

/** The breakers in a piece of equipment, in the order of its equipment.json. */
export function breakersIn({ body, actuators }: EquipmentType, equipment: string): Breaker[] {
  const parts = body.flatMap(({ id, type, paths }) => {
    const path = paths['electricity']
    return path ? [{ id, type, path }] : []
  })
  const breakers = parts.filter(({ type }) => type === 'breaker')
  const isFed = (place: string, by: string): boolean =>
    parts.some(
      ({ id, path }) =>
        path.to === place && path.from !== place && (id === by || isFed(path.from, by)),
    )
  return breakers.flatMap(({ id, path: { from, to } }) => {
    const handle = actuators.find(({ moves, by }) => by.hand && moves.includes(id))
    if (!handle) return []
    const others = breakers.filter((it) => it.id !== id)
    const isMain = others.length > 0 && others.every((it) => isFed(it.path.from, id))
    return [{ id, point: `${equipment}/${handle.id}`, from, to, isMain }]
  })
}

export const hasVoltage = (flow: ElectricFlow | undefined): boolean =>
  (flow?.voltages ?? []).some((it) => it >= LIVE)

/** Whether the breaker tripped, a hand has opened it, or it is closed. */
export type BreakerState = 'closed' | 'open' | 'tripped'

export function breakerState(isOn: boolean, hasTripped: boolean): BreakerState {
  if (isOn) return 'closed'
  return hasTripped ? 'tripped' : 'open'
}

/** The electric power in kW that the cables bring to a piece of equipment, and take from it. */
function powerOf(
  { model, electricity }: Pick<Building, 'model' | 'electricity'>,
  equipment: string,
): [into: number, outOf: number] {
  let [into, outOf] = [0, 0]
  for (const { id, medium, from, to } of model.connections) {
    if (medium !== 'electricity' || from.id === to.id) continue
    if (from.id !== equipment && to.id !== equipment) continue
    const power = (electricity.get(id)?.power ?? 0) * (to.id === equipment ? 1 : -1)
    if (power > 0) into += power
    else outOf -= power
  }
  return [into, outOf]
}

/** The electric power in kW that the cables bring to a piece of equipment. */
export const powerInto = (
  building: Pick<Building, 'model' | 'electricity'>,
  equipment: string,
): number => powerOf(building, equipment)[0]

/** The same, or what leaves it when it only gives electricity to others. */
export const powerThrough = (
  building: Pick<Building, 'model' | 'electricity'>,
  equipment: string,
): number => Math.max(...powerOf(building, equipment))

/** Whether a cable joins this piece of equipment. */
export const hasCable = ({ connections }: Pick<Model, 'connections'>, equipment: string): boolean =>
  connections.some(
    ({ medium, from, to }) =>
      medium === 'electricity' && (from.id === equipment || to.id === equipment),
  )

/**
 * The electric power in kW that comes into the building. `undefined` when nothing in it brings
 * electricity, or when a recording from before there was any does not tell.
 */
export function powerIntoBuilding(building: Building): number | undefined {
  const { model, electricity } = building
  const sources = model.equipment.filter((it) =>
    typeIn(model, it.type)?.body.some(({ type }) => type === 'electricity-supply'),
  )
  if (sources.length === 0 || electricity.size === 0) return undefined
  const ids = new Set(sources.map(({ id }) => id))
  return model.connections.reduce((sum, { id, from, to }) => {
    const power = electricity.get(id)?.power ?? 0
    return sum + (ids.has(from.id) ? power : ids.has(to.id) ? -power : 0)
  }, 0)
}

const keyOf = (equipment: string, place: string) => `${equipment} ${place}`

/** What needs electricity and gets it only through this breaker, in the order of the building. */
export function behindBreaker(model: Model, equipment: string, breaker: Breaker): Equipment[] {
  // The way back to the supply is closed, because the breaker itself is never passed.
  const seen = new Set([keyOf(equipment, breaker.from), keyOf(equipment, breaker.to)])
  const next: End[] = [{ id: equipment, port: breaker.to }]
  const go = (id: string, port: string) => {
    if (seen.has(keyOf(id, port))) return
    seen.add(keyOf(id, port))
    next.push({ id, port })
  }
  const cables = model.connections.filter(({ medium }) => medium === 'electricity')
  // What is added to a list while it is read is read too.
  for (const { id, port } of next) {
    for (const { from, to } of cables) {
      if (from.id === id && from.port === port) go(to.id, to.port)
      if (to.id === id && to.port === port) go(from.id, from.port)
    }
    for (const { paths } of typeOf(model, id)?.body ?? []) {
      const path = paths['electricity']
      if (path?.from === port) go(id, path.to)
      if (path?.to === port) go(id, path.from)
    }
  }
  seen.delete(keyOf(equipment, breaker.from))
  return model.equipment.filter((it) => {
    const place = typeIn(model, it.type)?.power?.from
    return place !== undefined && seen.has(keyOf(it.id, place))
  })
}

/** What the cables behind a breaker go to first. It is empty for one that is not used. */
export function fedDirectly(model: Model, equipment: string, { to: place }: Breaker): Equipment[] {
  const isHere = ({ id, port }: End) => id === equipment && port === place
  const ids = model.connections
    .filter(({ medium }) => medium === 'electricity')
    .flatMap(({ from, to }) => (isHere(from) ? to.id : isHere(to) ? from.id : []))
  return model.equipment.filter(({ id }) => ids.includes(id))
}

/** Whether equipment of this type lights its room, or has the sockets of it. */
export const isLighting = (type: EquipmentType | undefined): boolean =>
  type?.body.some((part) => part.type === 'lighting') ?? false
export const isSockets = (type: EquipmentType | undefined): boolean =>
  type?.body.some((part) => part.type === 'sockets') ?? false

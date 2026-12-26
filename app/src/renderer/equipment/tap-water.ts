import type { Model } from '../../shared/api'
import { type BodyPart, typeIn } from './type'

type Joined = Pick<Model, 'equipment' | 'connections' | 'own_equipment_types'>

/** A valve that a hand turns, by its equipment and what moves it. */
export interface HandValve {
  readonly equipment: string
  readonly point: string
}

/** Where the water goes that people use: from the street to the taps, and back to be warm again. */
export interface TapWater {
  /** What this water passes, and what it would pass if it was connected. */
  readonly equipment: ReadonlySet<string>
  /** The ids of its pipes. */
  readonly connections: ReadonlySet<string>
  /** Those of them that nothing has warmed the water in yet. */
  readonly cold: ReadonlySet<string>
  /** The parts that it passes, such as `taps-1/basin`. */
  readonly parts: ReadonlySet<string>
  /** The flows that come from the street. */
  readonly fromStreet: readonly string[]
  /** The first valves that all of it passes. They shut the water of the building. */
  readonly supplyValves: readonly HandValve[]
}

const MAIN = 'water-main'
const TAP = 'tap'
/** Water is warmer after these. */
const WARMS: ReadonlySet<string> = new Set(['plate-heat-exchanger', TAP])

/** One way through a part, between two places. */
interface Path {
  readonly equipment: string
  readonly part: BodyPart
  readonly path: string
  readonly from: string
  readonly to: string
}

const known = new WeakMap<Joined['connections'], { of: Joined; found: TapWater }>()

/** The tap water of a building. It follows from its connections and from the parts of its equipment. */
export function tapWaterOf(model: Joined): TapWater {
  const before = known.get(model.connections)
  // Other values of the same building, such as the name of a room, change nothing here.
  if (before?.of.equipment === model.equipment) return before.found
  const found = findTapWater(model)
  known.set(model.connections, { of: model, found })
  return found
}

function findTapWater(model: Joined): TapWater {
  const at = (equipment: string, place: string) => `${equipment}/${place}`
  const paths = model.equipment.flatMap(({ id, type }) =>
    (typeIn(model, type)?.body ?? []).flatMap((part) =>
      Object.entries(part.paths).flatMap(([path, ends]): Path[] =>
        ends ? [{ equipment: id, part, path, from: at(id, ends.from), to: at(id, ends.to) }] : [],
      ),
    ),
  )
  const pipes = model.connections
    .filter(({ medium }) => medium === 'water')
    .map(({ id, from, to }) => ({ id, from: at(from.id, from.port), to: at(to.id, to.port) }))
  const mains = paths.filter(({ part }) => part.type === MAIN)

  /** All places that water gets to from the street, through the paths that `lets` allows. */
  const reached = (lets: (path: Path, isForwards: boolean) => boolean): ReadonlySet<string> => {
    const places = new Set(mains.map(({ to }) => to))
    // What is added to a set while it is read is read too.
    for (const place of places) {
      for (const { from, to } of pipes) {
        if (from === place) places.add(to)
        if (to === place) places.add(from)
      }
      for (const path of paths) {
        if (path.part.type === MAIN) continue
        if (path.from === place && lets(path, true)) places.add(path.to)
        if (path.to === place && lets(path, false)) places.add(path.from)
      }
    }
    return places
  }

  const all = reached(() => true)
  const cold = reached(
    ({ part }, isForwards) => !WARMS.has(part.type) && (part.type !== 'check-valve' || isForwards),
  )
  const isHandValve = ({ equipment, part }: Path) =>
    part.type === 'shut-off-valve' && valveOf(model, equipment, part.id) !== undefined
  const beforeValves = reached((path) => !isHandValve(path) && !WARMS.has(path.part.type))
  const passed = paths.filter(({ from, to }) => all.has(from) || all.has(to))
  return {
    equipment: new Set(
      [...passed, ...paths.filter(({ part }) => part.type === TAP || part.type === MAIN)].map(
        ({ equipment }) => equipment,
      ),
    ),
    parts: new Set(passed.map(({ equipment, part }) => `${equipment}/${part.id}`)),
    connections: new Set(pipes.filter(({ from }) => all.has(from)).map(({ id }) => id)),
    cold: new Set(pipes.filter(({ from }) => cold.has(from)).map(({ id }) => id)),
    fromStreet: mains.map(({ equipment, part, path }) => `${equipment}/${part.id}/${path}`),
    supplyValves: paths
      .filter((path) => isHandValve(path) && beforeValves.has(path.from))
      .flatMap(({ equipment, part }) => valveOf(model, equipment, part.id) ?? []),
  }
}

/** What a hand turns to move this part. */
function valveOf(model: Joined, equipment: string, part: string): HandValve | undefined {
  const type = model.equipment.find(({ id }) => id === equipment)?.type
  const mover = typeIn(model, type)?.actuators.find(
    ({ moves, by }) => by.hand && moves.includes(part),
  )
  return mover && { equipment, point: `${equipment}/${mover.id}` }
}

/** The flows of water that leave the building at the taps of a piece of equipment. */
export function tapsOf(model: Joined, equipment: string): string[] {
  const type = model.equipment.find(({ id }) => id === equipment)?.type
  return (typeIn(model, type)?.body ?? [])
    .filter((part) => part.type === TAP)
    .flatMap((part) => Object.keys(part.paths).map((path) => `${equipment}/${part.id}/${path}`))
}

type Flows = ReadonlyMap<string, { readonly flow: number }>

/** Less than this many l/s drips through no tap, and is what is left of a calculation. */
const LEAST = 0.0005

/** How much water passes in l/s. It is exactly 0 when nothing does. */
export function litresIn(flows: Flows, ids: readonly string[]): number {
  const all = ids.reduce((sum, id) => sum + (flows.get(id)?.flow ?? 0), 0)
  return Math.abs(all) < LEAST ? 0 : all
}

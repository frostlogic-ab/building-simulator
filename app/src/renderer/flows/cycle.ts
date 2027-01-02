import type { RefrigerantPlace } from '../../shared/api'
import { typeIn } from '../equipment/type'
import type { Building } from '../state/building'
import {
  lookOfRefrigerant,
  type Passing,
  refrigerantIn,
  type RefrigerantState,
} from './refrigerant'

/** What happens to the refrigerant along one side of a cycle. */
export type Change = 'compressing' | 'condensing' | 'expanding' | 'evaporating'

/** What the refrigerant has become at the end of a side, for its colour. */
export const BECOMES: Readonly<Record<Change, RefrigerantState>> = {
  compressing: 'hot-gas',
  condensing: 'liquid',
  expanding: 'mixture',
  evaporating: 'cold-gas',
}

/**
 * What the refrigerant really is at the end of a side. Above its critical point a cooler makes no liquid
 * of it, and it leaves a compressor as neither gas nor liquid.
 */
export const stateAfter = ({
  change,
  places,
}: Pick<Side, 'change' | 'places'>): RefrigerantState =>
  places.at(-1)?.phase === 'supercritical' ? 'supercritical' : BECOMES[change]

/** One side of a cycle: from one corner to the next. */
export interface Side {
  readonly change: Change
  /** The part that does it, such as `chiller-1/compressor`. */
  readonly part: string
  /** All parts along it, also the receiver behind a condenser. */
  readonly parts: readonly string[]
  /** All parts and pipes along it, by the ids that streams have. */
  readonly flows: readonly string[]
  /** Where it starts, such as `chiller-1/suction-gas`. The side before it ends there. */
  readonly from: string
  /** Other places with the same refrigerant as where it starts: only open valves are in between. */
  readonly alike: readonly string[]
  /** The state of the refrigerant on the way, from one end to the other. */
  readonly places: readonly RefrigerantPlace[]
}

/** One way round a refrigerant circuit. */
export interface Cycle {
  /** Where the gas comes to its compressor, such as `chiller-1/suction-gas`. */
  readonly id: string
  /** The number of the refrigerant, such as `R290`. */
  readonly designation: string
  readonly refrigerant: string
  /** The first one is that of the compressor. */
  readonly sides: readonly Side[]
  /** Without this the circuit rests: nothing goes round, and what is left of the pressure evens out. */
  readonly isRunning: boolean
}

interface Step {
  readonly id: string
  readonly from: string
  readonly to: string
  readonly passing: Passing
  /** The type of the part in equipment.json. `undefined` for a pipe. */
  readonly type: string | undefined
}

type Refrigerated = Pick<Building, 'model' | 'refrigerant_circuits'>

const known = new WeakMap<object, Map<string, readonly Cycle[]>>()

/**
 * The cycles that the compressors of a piece of equipment drive: one for each temperature at which
 * something is cooled. Each goes through the evaporator that most refrigerant passes now, which can be
 * in other equipment. It has none without a compressor, or when its pipes lead nowhere.
 */
export function cyclesOf(building: Refrigerated, equipment: string): readonly Cycle[] {
  const { refrigerant_circuits: circuits } = building
  if (!circuits) return []
  const found = known.get(circuits) ?? new Map<string, readonly Cycle[]>()
  known.set(circuits, found)
  const before = found.get(equipment)
  if (before) return before
  const cycles = findCycles(building, equipment)
  found.set(equipment, cycles)
  return cycles
}

/** The side of a cycle that a part belongs to. */
export const sideWith = ({ sides }: Cycle, part: string | null): Side | undefined =>
  sides.find(({ parts }) => part !== null && parts.includes(part))

const isCompressor = ({ type }: Step) => type === 'compressor'
const isValve = ({ type }: Step) => type === 'expansion-valve'
const isEvaporator = ({ type }: Step) => type?.endsWith('-evaporator') === true
const isCondenser = ({ type }: Step) => type?.endsWith('-condenser') === true
const amount = ({ passing }: Step) => Math.abs(passing.flow)

function findCycles(building: Refrigerated, equipment: string): Cycle[] {
  const { model } = building
  const types = new Map(model.equipment.map(({ id, type }) => [id, typeIn(model, type)]))
  const steps = [...refrigerantIn(building)]
    .flatMap(([id, passing]): Step[] => {
      if (!passing.ends) return []
      const [from, to] = passing.ends
      const [owner = '', part] = id.split('/')
      const type = types.get(owner)?.body.find((it) => it.id === part)?.type
      return [{ id, from, to, passing, type: part === undefined ? undefined : type }]
    })
    // Of two ways that are as long, the one that more takes is found first.
    .sort((a, b) => amount(b) - amount(a))
  const own = steps.filter((it) => isCompressor(it) && it.id.startsWith(`${equipment}/`))
  // In the order of its parts, so that nothing changes places when another one gets more.
  const order = types.get(equipment)?.body.map(({ paths }) => paths['refrigerant']?.from) ?? []
  const starts = [...new Set(own.map(({ from }) => from))].sort(
    (a, b) => order.indexOf(placeIn(a)) - order.indexOf(placeIn(b)),
  )
  return starts.flatMap((start): Cycle[] => {
    const beside = own.filter(({ from }) => from === start)
    const [compressor] = beside
    const way = compressor && wayRound(steps, compressor)
    if (!way) return []
    const { designation, refrigerant } = compressor.passing.circuit
    return [
      {
        id: start,
        designation,
        refrigerant,
        sides: sidesOf(way),
        isRunning: beside.some(({ passing }) => lookOfRefrigerant(passing.flow).strength > 0),
      },
    ]
  })
}

const placeIn = (place: string) => place.slice(place.indexOf('/') + 1)

/** From a compressor round to where it takes its gas, past the evaporator that has most to do. */
function wayRound(steps: readonly Step[], compressor: Step): Step[] | undefined {
  const others = steps.filter((it) => !isEvaporator(it))
  // Behind the evaporator nothing but pipes is left. A compressor there has a cycle of its own.
  const back = others.filter((it) => !isCompressor(it))
  for (const evaporator of steps.filter(isEvaporator)) {
    const there = shortestWay(others, compressor.to, evaporator.from)
    const home = there && shortestWay(back, evaporator.to, compressor.from)
    if (home) return [compressor, ...there, evaporator, ...home]
  }
  return undefined
}

/** The fewest steps from one place to another, in the normal direction of each. */
function shortestWay(steps: readonly Step[], from: string, to: string): Step[] | undefined {
  const last = new Map<string, Step | null>([[from, null]])
  // What is added to a map while it is read is read too.
  for (const place of last.keys()) {
    if (place === to) break
    for (const step of steps) if (step.from === place && !last.has(step.to)) last.set(step.to, step)
  }
  if (!last.has(to)) return undefined
  const way: Step[] = []
  for (let step = last.get(to); step; step = last.get(step.from)) way.unshift(step)
  return way
}

/** A valve that takes less than this share of the pressure only decides which way is taken. */
const LEAST_DROP = 0.1

const isDrop = ({ passing: { places } }: Step): boolean => {
  const [before = 0, after = 0] = [places[0], places.at(-1)].map((it) => it?.place.pressure ?? 0)
  return after < before * (1 - LEAST_DROP)
}

/** Cuts a way into its sides. */
function sidesOf(way: readonly Step[]): Side[] {
  const evaporator = way.findIndex(isEvaporator)
  // The valve before the evaporator counts, even while the pressures are nearly the same.
  const last = way.findLastIndex((it, i) => i < evaporator && isValve(it))
  const pieces: { change: Change; steps: Step[] }[] = []
  way.forEach((step, i) => {
    const piece = pieces.at(-1)
    if (isCompressor(step)) pieces.push({ change: 'compressing', steps: [step] })
    else if (isValve(step) && (i === last || isDrop(step))) {
      // The pipe to the valve goes with it, so that what leaves the receiver is a corner.
      const { steps = [] } = piece?.change === 'condensing' ? piece : {}
      const kept = steps.findLastIndex(({ type }) => type !== undefined) + 1
      const pipes = kept > 0 ? steps.splice(kept) : []
      pieces.push({ change: 'expanding', steps: [...pipes, step] })
    } else if (piece?.change === 'condensing' || piece?.change === 'evaporating') {
      piece.steps.push(step)
    } else {
      const change = piece?.change === 'expanding' && i > last ? 'evaporating' : 'condensing'
      pieces.push({ change, steps: [step] })
    }
  })
  return pieces.map(({ change, steps }, i): Side => {
    const parts = steps.filter(({ type }) => type !== undefined)
    const main = parts.find((it) => isEvaporator(it) || isCondenser(it)) ?? parts.at(-1) ?? steps[0]
    return {
      change,
      part: partOf(main?.id ?? ''),
      parts: parts.map(({ id }) => partOf(id)),
      flows: steps.map(({ id }) => id),
      from: steps[0]?.from ?? '',
      alike: throughOpenValves(pieces.at(i - 1)?.steps ?? []),
      places: steps.flatMap(({ type, passing: { places } }) =>
        // In a receiver liquid and gas lie apart, and what leaves it is only one of them.
        (type === 'receiver'
          ? places.filter(({ share }) => share === 0 || share === 1)
          : places
        ).map(({ place }) => place),
      ),
    }
  })
}

/** Where the valves begin that stand open at the end of some steps, the last one first. */
function throughOpenValves(steps: readonly Step[]): string[] {
  const first = steps.findLastIndex((it) => !isValve(it) || isDrop(it)) + 1
  return steps
    .slice(first)
    .map(({ from }) => from)
    .reverse()
}

/** `chiller-1/compressor/refrigerant` is the way through `chiller-1/compressor`. */
const partOf = (flow: string) => flow.split('/').slice(0, 2).join('/')

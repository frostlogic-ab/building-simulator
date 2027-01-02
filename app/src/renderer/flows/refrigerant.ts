import { Color } from 'three/webgpu'
import type { RefrigerantCircuit, RefrigerantPhase, RefrigerantPlace } from '../../shared/api'
import { typeIn } from '../equipment/type'
import type { Building } from '../state/building'
import { liquidShareOf } from './saturation'

/** What the refrigerant is where it is looked at. A gas is hot behind a compressor, and cold before it. */
export type RefrigerantState = 'hot-gas' | 'supercritical' | 'liquid' | 'mixture' | 'cold-gas'

/**
 * The colours of the 3D design, and what the legend calls them. The design has none for a refrigerant
 * above its critical point. This one can be told from the others with every form of colour blindness.
 */
export const REFRIGERANT: Readonly<Record<RefrigerantState, { name: string; colour: Color }>> = {
  'hot-gas': { name: 'Hot gas', colour: new Color('#ff5136') },
  supercritical: { name: 'Above critical', colour: new Color('#e678b4') },
  liquid: { name: 'Liquid', colour: new Color('#ffc247') },
  mixture: { name: 'Mixture', colour: new Color('#58d2ff') },
  'cold-gas': { name: 'Cold gas', colour: new Color('#6f86ff') },
}

type Seen = Pick<RefrigerantPlace, 'phase' | 'temperature' | 'gas_share'>

/**
 * From here on, a gas is hot, in °C. What an evaporator gives is colder than the room or the water that
 * it cools, and what leaves a compressor is warmer than the outdoor air that is to cool it. The colour
 * changes within some degrees around it, so that a pipe that cools down does not blink.
 */
const [HOT_FROM, AROUND] = [30, 5]

/**
 * A mixture with less gas than the first is liquid with a few bubbles, as in a receiver that is half
 * full, and one with more than the second is gas with a few drops. Behind an expansion valve a tenth
 * or more is gas. The colour changes at once there: half way between yellow and blue is grey, which
 * would look like a state of its own.
 */
const [BUBBLES, DROPS] = [0.065, 0.98]

/** What the calculated phase is to the eye. */
function phaseOf({ phase, gas_share: gas }: Seen): RefrigerantPhase {
  if (phase !== 'mixture') return phase
  if (gas < BUBBLES) return 'liquid'
  return gas > DROPS ? 'gas' : 'mixture'
}

export function stateOf(seen: Seen): RefrigerantState {
  const { temperature } = seen
  const isHot = temperature >= HOT_FROM
  const states: Record<RefrigerantPhase, RefrigerantState> = {
    liquid: 'liquid',
    mixture: 'mixture',
    gas: isHot ? 'hot-gas' : 'cold-gas',
    // Neither of both, however warm it is: it only gets denser as it cools down.
    supercritical: 'supercritical',
  }
  return states[phaseOf(seen)]
}

/** The colour of the refrigerant in a place. It is written to `out`. */
export function colourOfRefrigerant(seen: Seen, out = new Color()): Color {
  const phase = phaseOf(seen)
  if (phase !== 'gas') return out.copy(REFRIGERANT[phase].colour)
  const cold = REFRIGERANT['cold-gas'].colour
  const share = (seen.temperature - HOT_FROM + AROUND) / (2 * AROUND)
  return out.lerpColors(cold, REFRIGERANT['hot-gas'].colour, Math.min(1, Math.max(0, share)))
}

/** The refrigerant that passes a part or a pipe. */
export interface Passing {
  /** g/s in the normal direction. Below zero, it goes the other way. */
  readonly flow: number
  /** Its state on the way, from where it normally enters, 0, to where it leaves, 1. */
  readonly places: readonly { readonly share: number; readonly place: RefrigerantPlace }[]
  /** Where it normally enters and leaves, such as `chiller-1/hot-gas`. */
  readonly ends?: readonly [from: string, to: string]
  readonly circuit: RefrigerantCircuit
}

type Circuits = NonNullable<Building['refrigerant_circuits']>
const known = new WeakMap<Circuits, ReadonlyMap<string, Passing>>()
const NOTHING: ReadonlyMap<string, Passing> = new Map()

/**
 * The refrigerant everywhere in a building, by the ids that streams have: that of the connection for a
 * pipe, and for a part, for example, `chiller-1/condenser/refrigerant`.
 */
export function refrigerantIn({
  model,
  refrigerant_circuits: circuits,
}: Pick<Building, 'model' | 'refrigerant_circuits'>): ReadonlyMap<string, Passing> {
  if (!circuits) return NOTHING
  const before = known.get(circuits)
  if (before) return before
  const found = new Map<string, Passing>()
  const types = new Map(model.equipment.map(({ id, type }) => [id, typeIn(model, type)]))
  const pipes = new Map(model.connections.map((it) => [it.id, it]))
  for (const circuit of circuits) {
    const { places, flows } = circuit
    const between = new Map<string, RefrigerantPlace>()
    const inside = new Map<string, RefrigerantPlace[]>()
    for (const place of places) {
      const { at } = place
      if (at.type === 'between') between.set(`${at.equipment}/${at.place}`, place)
      else {
        const part = `${at.equipment}/${at.part}`
        const sections = inside.get(part) ?? []
        sections[at.section] = place
        inside.set(part, sections)
      }
    }
    for (const { through, flow } of flows) {
      const part = through.type === 'part' ? `${through.equipment}/${through.part}` : ''
      const pipe = through.type === 'pipe' ? pipes.get(through.connection) : undefined
      const path =
        through.type === 'part'
          ? types.get(through.equipment)?.body.find(({ id }) => id === through.part)?.paths[
              'refrigerant'
            ]
          : undefined
      const ends: readonly [string, string] | undefined = pipe
        ? [`${pipe.from.id}/${pipe.from.port}`, `${pipe.to.id}/${pipe.to.port}`]
        : through.type === 'part' && path
          ? [`${through.equipment}/${path.from}`, `${through.equipment}/${path.to}`]
          : undefined
      const sections = inside.get(part) ?? []
      const [start, end] = (ends ?? []).map((it) => between.get(it))
      const all = [
        ...(start ? [{ share: 0, place: start }] : []),
        ...sections.map((place, i) => ({ share: (i + 0.5) / sections.length, place })),
        ...(end ? [{ share: 1, place: end }] : []),
      ]
      const id = through.type === 'pipe' ? through.connection : `${part}/refrigerant`
      if (all.length > 0) found.set(id, { flow, places: all, circuit, ...(ends && { ends }) })
    }
  }
  known.set(circuits, found)
  return found
}

/**
 * What passes a pipe that several others share: all of it together, in the state of the one that takes
 * most. `undefined` when the core has none of them.
 */
export function passingIn(
  all: ReadonlyMap<string, Passing>,
  flow: string,
  mixedWith: readonly string[] = [],
): Passing | undefined {
  const first = all.get(flow)
  if (mixedWith.length === 0) return first
  const found = [flow, ...mixedWith].flatMap((id) => all.get(id) ?? [])
  const most = found.reduce<Passing | undefined>(
    (best, it) => (best && Math.abs(best.flow) >= Math.abs(it.flow) ? best : it),
    undefined,
  )
  return most && { ...most, flow: found.reduce((sum, it) => sum + it.flow, 0) }
}

/** The place that is nearest to a share of the way. */
export function placeAt({ places }: Passing, share: number): RefrigerantPlace {
  const [first] = places
  if (!first) throw new Error('Refrigerant is somewhere')
  return places.reduce((best, it) =>
    Math.abs(it.share - share) < Math.abs(best.share - share) ? it : best,
  ).place
}

const knownLevels = new WeakMap<Circuits, ReadonlyMap<string, number>>()
const NO_LEVELS: ReadonlyMap<string, number> = new Map()

/**
 * How high the liquid stands in each receiver, from 0 to 1, by its part, such as `chiller-1/receiver`.
 * It follows from the calculated pressure and the share of gas, as in the core.
 */
export function liquidLevels({
  model,
  refrigerant_circuits: circuits,
}: Pick<Building, 'model' | 'refrigerant_circuits'>): ReadonlyMap<string, number> {
  if (!circuits) return NO_LEVELS
  const before = knownLevels.get(circuits)
  if (before) return before
  const types = new Map(model.equipment.map(({ id, type }) => [id, typeIn(model, type)]))
  const levels = new Map<string, number>()
  for (const { designation, places } of circuits) {
    for (const { at, pressure, gas_share: gas } of places) {
      if (at.type !== 'inside') continue
      const part = types.get(at.equipment)?.body.find(({ id }) => id === at.part)
      if (part?.type !== 'receiver') continue
      const level = liquidShareOf(designation, pressure, gas)
      if (level !== undefined) levels.set(`${at.equipment}/${at.part}`, level)
    }
  }
  knownLevels.set(circuits, levels)
  return levels
}

const [before, after] = [new Color(), new Color()]

/** The colour of the refrigerant at a share of the way, between those of the places around it. */
export function colourAt({ places }: Passing, share: number, out: Color): Color {
  const next = places.findIndex((it) => it.share >= share)
  const to = places[next === -1 ? places.length - 1 : next]
  const from = places[Math.max(0, next - 1)] ?? to
  if (!from || !to) return out
  colourOfRefrigerant(to.place, after)
  if (to.share === from.share || next === -1) return out.copy(after)
  colourOfRefrigerant(from.place, before)
  return out.lerpColors(before, after, (share - from.share) / (to.share - from.share))
}

/**
 * With so many g/s it moves as fast as it gets in the picture, and with fewer than the least it stands
 * still. Less than that creeps through the pipes for hours after a plant has stopped, and cools nothing.
 */
const [FULL, LEAST] = [100, 0.5]
/** The speeds in the picture, in m/s. */
const [SLOWEST, FASTEST] = [0.15, 1.2]

/**
 * How the refrigerant moves when so many g/s pass. The gas is really many times as fast as the liquid.
 * In the picture both go at the same speed, which follows the mass, so that one can follow it round.
 */
export function lookOfRefrigerant(flow: number): { speed: number; strength: number } {
  const size = Math.abs(flow)
  if (size < LEAST) return { speed: 0, strength: 0 }
  // The root lets a small plant be seen beside a large one.
  const share = Math.sqrt(Math.min(1, size / FULL))
  return {
    speed: Math.sign(flow) * (SLOWEST + (FASTEST - SLOWEST) * share),
    strength: 0.45 + 0.55 * share,
  }
}

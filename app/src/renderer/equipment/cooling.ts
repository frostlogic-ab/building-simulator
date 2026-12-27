import type { Model } from '../../shared/api'
import type { Building } from '../state/building'
import { typeIn } from './type'

type Joined = Pick<Model, 'equipment' | 'connections' | 'own_equipment_types'>

/** What cools the building: the equipment, and the pipes with cold water, brine and refrigerant. */
export interface Cooling {
  readonly equipment: ReadonlySet<string>
  /** The ids of its pipes, and of the ducts that only it uses. */
  readonly connections: ReadonlySet<string>
  /** The equipment that only blows the heat away outdoors, and gives no room any air. */
  readonly outdoors: ReadonlySet<string>
  /** That, and the equipment that takes the air of its room and blows it back. */
  readonly movesOwnAir: ReadonlySet<string>
}

/** The parts that cool water, or that take the heat of refrigerant away with it. */
const MACHINES: ReadonlySet<string> = new Set(['water-evaporator', 'water-condenser'])
/**
 * The parts that use cold water. One of them can be in a building without a chiller of its own. Its
 * water is then a part of the cooling too, unless it also passes one of `WARMS`.
 */
const USERS: ReadonlySet<string> = new Set(['chilled-beam', 'cooling-coil'])
/** The parts that only heating water passes. */
const WARMS: ReadonlySet<string> = new Set([
  'radiator',
  'ceiling-panel',
  'heating-coil',
  'plate-heat-exchanger',
  'district-heating',
])
/** The parts where one way of the water mixes with another. */
const MIXES: ReadonlySet<string> = new Set(['layered-tank', 'tank'])
/** The parts where air gives its heat to refrigerant or takes it up. */
const WITH_AIR: ReadonlySet<string> = new Set(['air-evaporator', 'air-condenser'])
const OUTDOOR = 'outdoor'

const known = new WeakMap<Joined['connections'], { of: Joined; found: Cooling }>()

/** The cooling of a building. It follows from its connections and from the parts of its equipment. */
export function coolingOf(model: Joined): Cooling {
  const before = known.get(model.connections)
  // Other values of the same building, such as the name of a room, change nothing here.
  if (before?.of.equipment === model.equipment) return before.found
  const found = findCooling(model)
  known.set(model.connections, { of: model, found })
  return found
}

function findCooling(model: Joined): Cooling {
  const at = (equipment: string, place: string) => `${equipment}/${place}`
  const parts = model.equipment.flatMap(({ id, type }) =>
    (typeIn(model, type)?.body ?? []).map((part) => ({ equipment: id, part })),
  )
  const waterPlaces = ({ equipment, part }: (typeof parts)[number]): string[][] => {
    const ways = Object.entries(part.paths).flatMap(([path, ends]) =>
      ends && isWater(path) ? [[at(equipment, ends.from), at(equipment, ends.to)]] : [],
    )
    return MIXES.has(part.type) ? [ways.flat()] : ways
  }
  const joined = parts.flatMap(waterPlaces)
  const pipes = model.connections
    .filter(({ medium }) => medium === 'water')
    .map(({ id, from, to }) => ({ id, ends: [at(from.id, from.port), at(to.id, to.port)] }))
  const all = [...joined, ...pipes.map(({ ends }) => ends)]

  const placesIn = (kinds: ReadonlySet<string>) =>
    parts.filter(({ part }) => kinds.has(part.type)).map((it) => waterPlaces(it).flat())
  /** Everywhere that the water of these places gets to. */
  const reached = (from: readonly string[]): ReadonlySet<string> => {
    const found = new Set(from)
    // What is added to a set while it is read is read too.
    for (const place of found) {
      for (const ends of all) if (ends.includes(place)) for (const it of ends) found.add(it)
    }
    return found
  }
  const places = new Set(reached(placesIn(MACHINES).flat()))
  const warm = new Set(placesIn(WARMS).flat())
  for (const user of placesIn(USERS)) {
    if (user.some((it) => places.has(it))) continue
    const around = reached(user)
    if ([...around].some((it) => warm.has(it))) continue
    for (const it of around) places.add(it)
  }

  const refrigerant = model.connections.filter(({ medium }) => medium === 'refrigerant')
  const equipment = new Set([
    ...[...places].map((place) => place.slice(0, place.indexOf('/'))),
    ...refrigerant.flatMap(({ from, to }) => [from.id, to.id]),
    ...parts.filter(({ part }) => WITH_AIR.has(part.type)).map((it) => it.equipment),
  ])
  const ducts = model.connections.filter(({ medium }) => medium === 'air')
  const outdoors = new Set(
    [...equipment].filter((id) => {
      const own = ducts.filter(({ from, to }) => from.id === id || to.id === id)
      return own.length > 0 && own.every(({ from, to }) => [from.id, to.id].includes(OUTDOOR))
    }),
  )
  const inRooms = [...equipment].filter((id) => {
    const hasFan = parts.some((it) => it.equipment === id && it.part.type === 'fan')
    return hasFan && !ducts.some(({ from, to }) => from.id === id || to.id === id)
  })
  return {
    equipment,
    outdoors,
    movesOwnAir: new Set([...outdoors, ...inRooms]),
    connections: new Set([
      ...pipes.filter(({ ends }) => ends.some((it) => places.has(it))).map(({ id }) => id),
      ...refrigerant.map(({ id }) => id),
      ...ducts
        .filter(({ from, to }) => outdoors.has(from.id) || outdoors.has(to.id))
        .map(({ id }) => id),
    ]),
  }
}

/** Refrigerant and air have paths of their own names. All others are water. */
const isWater = (path: string): boolean => path !== 'refrigerant' && path !== 'air'

/** The heat that a litre of water, or of air, takes for each degree, in kJ. */
const [WATER_HEAT, AIR_HEAT] = [4.186, 0.0012 * 1.006]
/** What a machine cools: the way through its evaporator, and what flows there. */
const EVAPORATORS: Partial<Record<string, { path: string; heat: number }>> = {
  'water-evaporator': { path: 'water', heat: WATER_HEAT },
  'air-evaporator': { path: 'air', heat: AIR_HEAT },
}

/** What the parts that use cold water take from the rooms, by the same measure. */
const TAKERS: typeof EVAPORATORS = {
  'chilled-beam': { path: 'water', heat: -WATER_HEAT },
  'cooling-coil': { path: 'water', heat: -WATER_HEAT },
}

/**
 * How much the cooling of a building does now, in kW: what its evaporators take up, or what its rooms
 * give to cold water that comes from elsewhere. `undefined` without any cooling.
 */
export function coolingNow(building: Pick<Building, 'model' | 'flows'>): number | undefined {
  const { equipment } = coolingOf(building.model)
  if (equipment.size === 0) return undefined
  return coolingPower(building) ?? powerOf(TAKERS, building, (id) => equipment.has(id)) ?? 0
}

/**
 * How much heat the evaporators take up now, in kW: those of one piece of equipment, or of the whole
 * building. `undefined` when there are none.
 */
export const coolingPower = (
  building: Pick<Building, 'model' | 'flows'>,
  equipment?: string,
): number | undefined =>
  powerOf(EVAPORATORS, building, (id) => equipment === undefined || id === equipment)

function powerOf(
  kinds: typeof EVAPORATORS,
  { model, flows }: Pick<Building, 'model' | 'flows'>,
  counts: (equipment: string) => boolean,
): number | undefined {
  const all = model.equipment
    .filter(({ id }) => counts(id))
    .flatMap(({ id, type }) =>
      (typeIn(model, type)?.body ?? []).flatMap((part) => {
        const cooled = kinds[part.type]
        if (!cooled) return []
        const flow = flows.get(`${id}/${part.id}/${cooled.path}`)
        return [flow ? flow.flow * cooled.heat * (flow.start - flow.end) : 0]
      }),
    )
  return all.length > 0 ? all.reduce((sum, it) => sum + it, 0) : undefined
}

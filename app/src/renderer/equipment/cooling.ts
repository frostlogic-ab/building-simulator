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
/** The parts that use cold water. One of them can be in a building without a chiller of its own. */
const USERS: ReadonlySet<string> = new Set(['chilled-beam', 'cooling-coil'])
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

  const cools = parts.filter(({ part }) => MACHINES.has(part.type) || USERS.has(part.type))
  const places = new Set(cools.flatMap((it) => waterPlaces(it).flat()))
  // What is added to a set while it is read is read too.
  for (const place of places) {
    for (const ends of all) if (ends.includes(place)) for (const it of ends) places.add(it)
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

/**
 * How much heat the evaporators take up now, in kW: those of one piece of equipment, or of the whole
 * building. `undefined` when there are none.
 */
export function coolingPower(
  { model, flows }: Pick<Building, 'model' | 'flows'>,
  equipment?: string,
): number | undefined {
  const all = model.equipment
    .filter(({ id }) => equipment === undefined || id === equipment)
    .flatMap(({ id, type }) =>
      (typeIn(model, type)?.body ?? []).flatMap((part) => {
        const cooled = EVAPORATORS[part.type]
        if (!cooled) return []
        const flow = flows.get(`${id}/${part.id}/${cooled.path}`)
        return [flow ? flow.flow * cooled.heat * (flow.start - flow.end) : 0]
      }),
    )
  return all.length > 0 ? all.reduce((sum, it) => sum + it, 0) : undefined
}

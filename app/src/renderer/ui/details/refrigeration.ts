import { coolingPower } from '../../equipment/cooling'
import { type EquipmentType, isGasCooler, typeOf } from '../../equipment/type'
import { cyclesOf } from '../../flows/cycle'
import { lookOfRefrigerant, placeAt, refrigerantIn } from '../../flows/refrigerant'
import { boilsAt } from '../../flows/saturation'
import type { Building } from '../../state/building'
import { formatNumber, formatPower, formatTemperature } from '../format'
import type { Fact } from './equipment'
import { words } from './words'

/** The air outside, in kPa. A gauge shows how much more the refrigerant has. */
export const ATMOSPHERE = 101.325

/** With less than so many kW, the compressors stand still. */
const LEAST_POWER = 0.1
/** The heat that a litre of air takes for each degree, in kJ. */
const AIR_HEAT = 0.0012 * 1.006

const gauge = (pressure: number): string => `${formatNumber((pressure - ATMOSPHERE) / 100, 1)} bar`

/** Whether it is a plant that cools other equipment with its refrigerant. */
export const isCoolingOthers = ({ body, connections }: EquipmentType): boolean =>
  body.some(({ type }) => type === 'compressor') &&
  connections.some(({ medium }) => medium === 'refrigerant')

/** The equipment that a plant is joined to by its refrigerant. */
function joinedTo({ model }: Building, plant: string): ReadonlySet<string> {
  const joined = model.connections.filter(
    ({ medium, from, to }) => medium === 'refrigerant' && (from.id === plant || to.id === plant),
  )
  return new Set(joined.map(({ from, to }) => (from.id === plant ? to.id : from.id)))
}

/** Whether a plant cools cabinets with food, as in a store. Others only cool rooms. */
export const hasCabinets = (building: Building, plant: string): boolean =>
  [...joinedTo(building, plant)].some((id) =>
    typeOf(building.model, id)?.body.some(({ type }) => type === 'display-case'),
  )

/** How much heat is taken up now by all that is connected to a plant, in kW. */
export function plantCooling(building: Building, plant: string): number {
  const all = [...joinedTo(building, plant)].map((id) => coolingPower(building, id) ?? 0)
  return Math.max(
    0,
    all.reduce((sum, it) => sum + it, 0),
  )
}

/** What a refrigeration plant, or the cooler that gives its heat to the air, does now. */
export function refrigerationFacts(building: Building, equipment: string): Fact[] {
  const type = typeOf(building.model, equipment)
  if (type && isGasCooler(type)) return coolerFacts(building, equipment, type)
  return type && isCoolingOthers(type) ? plantFacts(building, equipment, type) : []
}

function plantFacts(
  building: Building,
  equipment: string,
  { body, sensors }: EquipmentType,
): Fact[] {
  const cycles = cyclesOf(building, equipment)
  const hot = cycles.flatMap(({ sides }) => sides).find(({ change }) => change === 'condensing')
    ?.places[0]
  // By what they measure, because each type names its sensors in its own way.
  const meters = sensors.filter(({ measures }) => {
    const measured = typeof measures === 'object' ? measures['power']?.part : undefined
    return body.some(({ id, type }) => type === 'compressor' && id === measured)
  })
  const power = meters.reduce((sum, { id }) => {
    const value = building.points.get(`${equipment}/${id}`)?.true_value
    return sum + (typeof value === 'number' ? value : 0)
  }, 0)
  const cooling = plantCooling(building, equipment)
  const fact = (id: string, name: string, value: string): Fact => ({ id, name, value })
  return [
    ...(hot
      ? [
          fact(
            'hot-side',
            'Hot side',
            `${gauge(hot.pressure)}, ${formatTemperature(hot.temperature)}`,
          ),
        ]
      : []),
    ...cycles.flatMap(({ id, designation, sides }) => {
      const pressure = sides[0]?.places[0]?.pressure
      const celsius = pressure === undefined ? undefined : boilsAt(designation, pressure)
      const name = words(id.slice(id.indexOf('/') + 1).replace(/-gas$/, ''))
      return celsius === undefined
        ? []
        : [fact(`${id} boils`, `${name} side boils at`, formatTemperature(celsius))]
    }),
    fact(
      'heat-out',
      hasCabinets(building, equipment) ? 'Heat out of cabinets' : 'Heat out of cold rooms',
      formatPower(cooling),
    ),
    ...(power > LEAST_POWER
      ? [
          fact('electricity', 'Electricity', formatPower(power)),
          fact('cooling-per-kw', 'Cooling for each kW', formatNumber(cooling / power, 1)),
        ]
      : [
          fact('electricity', 'Electricity', formatPower(0)),
          fact('cooling-per-kw', 'Cooling for each kW', 'stopped'),
        ]),
  ]
}

function coolerFacts(building: Building, equipment: string, { body }: EquipmentType): Fact[] {
  const coil = body.find(({ type }) => type === 'air-condenser')
  const way = `${equipment}/${coil?.id ?? ''}`
  const passing = refrigerantIn(building).get(`${way}/refrigerant`)
  if (!passing) return []
  const [into, from] = [placeAt(passing, 0), placeAt(passing, 1)]
  const air = building.flows.get(`${way}/air`)
  const heat = air ? Math.max(0, air.flow * AIR_HEAT * (air.end - air.start)) : 0
  const isStill = lookOfRefrigerant(passing.flow).strength === 0
  const state = isStill
    ? 'stopped'
    : from.phase === 'supercritical'
      ? 'cools as dense gas'
      : 'turns to liquid'
  return [
    { id: 'heat-out', name: 'Heat out', value: formatPower(heat) },
    { id: 'gas-in', name: 'Refrigerant in', value: formatTemperature(into.temperature) },
    { id: 'gas-out', name: 'Refrigerant out', value: formatTemperature(from.temperature) },
    { id: 'pressure', name: 'Pressure', value: gauge(into.pressure) },
    { id: 'state', name: 'State', value: state },
  ]
}

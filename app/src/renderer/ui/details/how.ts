import type { PointId } from '../../../shared/api'
import { isCabinet } from '../../equipment/cold-goods'
import { breakersIn } from '../../equipment/electricity'
import { litresIn, tapWaterOf } from '../../equipment/tap-water'
import {
  type BodyPart,
  boreholesOf,
  type EquipmentType,
  isCo2Plant,
  isDryCooler,
  isServerRack,
  typeOf,
} from '../../equipment/type'
import { placeAt, REFRIGERANT, refrigerantIn, stateOf } from '../../flows/refrigerant'
import type { Building } from '../../state/building'
import { cabinetSteps } from './cabinets'
import { type Point, pointsOf } from './points'
import { formatNumber, formatTemperature } from '../format'
import { formatValue, words } from './words'

/** A live number of a part. It is the true one where there is one, as in the 3D view. */
export interface Live {
  readonly id: PointId
  readonly name: string
  readonly value: string
}

/** One part of a piece of equipment, and what it does. */
export interface Step {
  readonly id: string
  readonly title: string
  readonly text: string
  readonly live: readonly Live[]
}

/** What each kind of part does, by its type in equipment.json. */
const PARTS: Partial<Record<string, string>> = {
  damper: 'Opens to let the air through, and closes when the unit stops, so that no cold gets in.',
  filter: 'Takes dust out of the air. The more dust it holds, the more pressure it takes.',
  'heat-recovery-wheel':
    'Turns slowly between the two air streams. The air that leaves warms it, and it gives that heat to the air that comes in.',
  fan: 'Moves the air. At a higher speed it moves more, and uses much more electricity.',
  'heating-coil':
    'Hot water runs through its tubes and warms the air between them. It adds the heat that is still missing.',
  'cooling-coil': 'Cold water runs through its tubes and takes heat from the air between them.',
  'chilled-beam':
    'Cold water runs through a coil under the ceiling. The supply air blows out beside it and draws the warm air of the room through.',
  'control-valve': 'A motor opens it for more heating water, and closes it for less.',
  'shut-off-valve': 'Lets all of the water through, or none. Only a hand can turn it.',
  'check-valve': 'Lets the water through in one direction only.',
  'balancing-valve':
    'Is set once by hand, so that the right share of the water takes this way and not another one.',
  'heat-source': 'Hot water comes from here, and returns when it has given off its heat.',
  'district-heating':
    'Hot water arrives from the network in the street. It is hottest when it is coldest outdoors.',
  'plate-heat-exchanger':
    'Thin steel plates pass heat from one water to the other, without mixing the two.',
  'water-main': 'Cold water arrives from the street, and its pressure pushes it to the taps.',
  tap: 'Water leaves the building here when someone opens it.',
  'flow-meter': 'Measures how much water passes. With both temperatures, that gives the heat.',
  pump: 'Keeps the water moving through the building.',
  'expansion-vessel': 'Takes up the extra water when it gets warmer and needs more room.',
  radiator: 'Warm water heats the metal, and the metal heats the room.',
  'ceiling-panel':
    'Heating water keeps the plate warm. It radiates down on people and goods, so nothing stands in the way on the floor.',
  'electric-heater': 'Turns electricity into heat.',
  tank: 'Holds warm water for later. All of it has the same temperature.',
  'electricity-supply':
    'Electricity comes from the network in the street, in three phases of 230 V each.',
  breaker:
    'Lets the electricity through, or none. When too much current passes, it opens by itself, so that no cable gets too hot. Then only a hand can close it.',
  'electricity-meter':
    'Measures the voltage and the current in each phase. That gives the power and the energy.',
  lighting: 'The lamps of the room. They turn electricity into light, and all of it ends as heat.',
  sockets: 'What people plug in here uses electricity too. It ends as heat in the room.',
  compressor:
    'Squeezes the cold gas together. That makes it hot, and it takes nearly all of the electricity.',
  'water-condenser':
    'The hot gas turns to liquid here, and gives its heat to water that carries it out of the building.',
  'air-condenser': 'The hot gas turns to liquid here, and gives its heat to outdoor air.',
  receiver: 'Liquid refrigerant waits here until an evaporator asks for it.',
  'expansion-valve':
    'The pressure drops here. The liquid turns ice cold, and a part of it boils at once.',
  'water-evaporator':
    'The refrigerant boils, and pulls the heat that it needs for that from the water.',
  'air-evaporator':
    'Cold refrigerant boils in its tubes and takes heat from the air. The moisture of the air settles on its fins as frost.',
  'defrost-heater':
    'Melts the frost on the fins some times a day. Without that, no air would get through any more.',
  'layered-tank':
    'A store of cold water. It lets the compressor run long and calm, instead of starting all the time. Cold water stays at the bottom, because it is heavier.',
  'refrigerant-pipe': 'Takes the refrigerant from one part to the next.',
  'gas-outlet': 'Lets out the gas that collects above the liquid.',
  'safety-valve': 'Lets refrigerant out before the pressure gets dangerous.',
  'display-case': 'The goods stand here in cold air. They warm up much more slowly than it does.',
  'case-lighting': 'Lights the goods. All of its electricity becomes heat in the cabinet.',
  'night-blind': 'Comes down in front of an open cabinet at night, so that the cold stays in.',
  boreholes:
    'Brine runs down into the rock in long plastic pipes, and up again. The rock is as cold in summer as in winter, and takes up the heat. It gets a little warmer with the years.',
  custom: 'Your own program calculates what this part does.',
}

/** What a damper in the duct of a room does: one that measures its room, and one that follows that. */
const ROOM_DAMPERS = {
  leads:
    'Gives the room the air it needs. People breathe out CO₂. The more of it there is, or the warmer it gets, the further it opens.',
  follows:
    'Stands as the supply air damper of the room does, so that as much air leaves the room as comes in.',
} as const

/** The parts that cool with water, and what the valve before them does. */
const COOLS: ReadonlySet<string> = new Set(['chilled-beam', 'cooling-coil'])
const COLD_VALVE = 'A motor opens it for more cold water, and closes it for less.'

/** A heat exchanger that gives the heat of a refrigerant to the rock. */
const COOLS_FURTHER =
  'The refrigerant comes from the plant, and gives the rest of its heat to cold brine here. Each kilogram of it then takes more heat from the goods, so the compressors have less to do.'
/** What the pump before boreholes does. */
const TO_THE_ROCK =
  'Moves the brine through the heat exchanger and the boreholes. It stands still while the refrigerant is not warmer than the rock.'

/** What a cooler does while the refrigerant in it is above its critical point. */
const DENSE_GAS =
  'The gas gives its heat to the outdoor air here. It is above its critical point now, so it does not turn to liquid. It only gets colder and denser. In cooler weather it turns to liquid.'

/** What some parts of a plant with carbon dioxide do that no other machine has, by their ids. */
const IN_CO2_PLANT: Partial<Record<string, string>> = {
  'discharge-pipe':
    'The hot gas turns round in a steel bottle. The oil that it took along from the compressors runs down, and goes back to them.',
  'high-pressure-valve':
    'Holds the pressure on the hot side where the plant needs the least electricity. Behind it the pressure drops, and a part of the gas turns to liquid.',
  'flash-gas-valve':
    'Lets the gas above the liquid go straight back to the larger compressors. That holds the pressure in the receiver.',
  'heat-recovery-bypass':
    'Lets all of the hot gas go to the roof while no heat is taken out of it.',
  'extra-cooling-bypass': 'Lets the gas pass while nothing else cools it further.',
}
const TO_HEAT_RECOVERY = 'Is open when the hot gas warms water for the building first.'
const TO_EXTRA_COOLING = 'Is open when something colder than the outdoor air cools the gas further.'
/** The compressors of the first of two steps, and of the second one. */
const STEPS = {
  first:
    'Squeezes the gas from the freezers to the pressure of the other cabinets, and hands it to the larger compressors. Two steps use less electricity than one.',
  second:
    'Squeezes the gas to the pressure of the hot side. That makes it hot, and takes most of the electricity.',
} as const

/** What is not a heater, but does the same with electricity. */
const SERVERS =
  'The servers use electricity day and night. All of it becomes heat, which the room cannot keep.'
/** A coil that warms the outdoor air only to get rid of the heat. */
const GETS_RID =
  'The heat leaves the building here. The warm brine runs through its tubes, and outdoor air between them carries the heat away.'

/** The same for the parts that tap water passes, where that is something else. */
const TAP_WATER: Partial<Record<string, string>> = {
  'shut-off-valve': 'Lets the cold water in, or shuts it off. Only a hand can turn it.',
  'flow-meter': 'Counts every litre. Its wheel turns as fast as the water flows.',
  'plate-heat-exchanger':
    'Heating water makes the tap water hot here, warm enough to keep bacteria away. Thin steel plates keep the two waters apart.',
  pump: 'Keeps the hot water moving through the pipes, so that no tap runs cold first.',
  'check-valve':
    'Lets the water through in one direction only, so that hot water never gets into the cold.',
}

/** The parts where water comes into the building and where it leaves. */
const ENDS: ReadonlySet<string> = new Set(['water-main', 'tap'])

/** What a motor or a hand changes on a kind of part. */
const MOVES: Partial<Record<string, string>> = {
  damper: 'Open',
  'control-valve': 'Open',
  'shut-off-valve': 'Open',
  'heat-recovery-wheel': 'Speed',
  fan: 'Speed',
  pump: 'Speed',
  tap: 'Held open',
  'electric-heater': 'Power',
  compressor: 'Speed',
  'expansion-valve': 'Open',
  'defrost-heater': 'Power',
}

/** What each kind of point is, for equipment of which only the points are known. */
const POINTS: Record<Point['kind'], string> = {
  sensor: 'A sensor. What it reports can be a little late or wrong, as with a real one.',
  actuator: 'Follows what it is asked for, but takes its time to get there.',
  setpoint: 'What the equipment is asked to hold. Others on the network can write to it.',
  status: 'What the equipment says about itself on the network.',
  physical: 'Only a hand in the building can change it.',
}

/** What stands behind a sensor in the air, by what it measures in equipment.json. */
const SENSORS: Partial<Record<string, string>> = {
  'room-temperature':
    'Feels the air at the wall. Its plastic box warms up slowly, so it is some minutes late.',
  'room-co2':
    'People breathe out CO₂. The more of it there is, the more fresh air the room needs. The sensor sees it with infrared light.',
  'room-humidity':
    'Tells how much moisture the air carries. With the temperature, that gives the dew point: a surface colder than that gets wet.',
  'chilled-surface-temperature':
    'Feels the chilled beams where they are coldest. When that comes near the dew point, the room unit shuts their water.',
  'outdoor-temperature':
    'Hangs in a white screen that lets the wind through, so that the sun does not warm it.',
  'outdoor-humidity': 'Hangs in the same screen. Snow and rain must not touch it.',
  'wind-speed': 'The wind pushes the cups around. The faster they turn, the stronger it blows.',
  sun: 'A black plate under a glass dome warms up in the sun. That tells how strong the light is.',
}

/** The parts where water gives off heat or takes it up, so that its temperatures tell something. */
const HEATS: ReadonlySet<string> = new Set([
  'radiator',
  'ceiling-panel',
  'chilled-beam',
  'cooling-coil',
  'plate-heat-exchanger',
  'district-heating',
  'water-condenser',
  'water-evaporator',
  'layered-tank',
  'boreholes',
])

const FROST: Omit<Step, 'live'> = {
  id: 'frost-protection',
  title: 'Frost protection',
  text: 'If the water that leaves the coil gets too cold, the unit stops its fans, shuts the dampers and opens the heating valve. Nothing on the network can stop it.',
}

/**
 * How a piece of equipment works, part by part. The parts come from its equipment.json. When the
 * app does not have that, the points of the equipment take their place.
 */
export function howItWorks(building: Building, equipment: string): Step[] {
  const points = pointsOf(building, equipment)
  const type = typeOf(building.model, equipment)
  const cold = cabinetSteps(building, equipment)
  if (cold && type && isCabinet(type)) return cold
  if (!type || type.body.length === 0) {
    const sensing = ({ name }: Point): string | undefined => {
      const measures = type?.sensors.find(({ id }) => id === name)?.measures
      return typeof measures === 'string' ? SENSORS[measures] : undefined
    }
    return points.map((point) => ({
      id: point.name,
      title: words(point.name),
      text: sensing(point) ?? POINTS[point.kind],
      live: versionsOf(point),
    }))
  }

  // All breakers of a board but the main one do the same.
  const breakers = breakersIn(type, equipment)
  const groups = breakers.some(({ isMain }) => isMain)
    ? breakers.filter(({ isMain }) => !isMain).map(({ id }) => id)
    : []
  const parts = type.body.filter(({ id }) => !groups.includes(id) || id === groups[0])
  const { parts: ofTaps } = tapWaterOf(building.model)
  const ofParts = parts.map((part): Step => {
    if (part.id === groups[0]) {
      const text =
        'Each one protects the cable of its group, and opens by itself like the main one.'
      return { id: 'breakers', title: 'Breakers', text, live: [] }
    }
    const live = (names: readonly string[], title?: string): Live[] =>
      points
        .filter(({ name }) => names.includes(name))
        .map((point) => ({ ...liveOf(point), ...(title !== undefined && { name: title }) }))
    const moving = type.actuators.filter(({ moves }) => moves.includes(part.id))
    const measuring = type.sensors.filter((sensor) => partOf(sensor, type)?.id === part.id)
    return {
      id: part.id,
      title: words(part.id),
      text:
        (ofTaps.has(`${equipment}/${part.id}`) ? TAP_WATER[part.type] : undefined) ??
        (isAboveCritical(building, equipment, part) ? DENSE_GAS : undefined) ??
        textOf(part, type),
      live: [
        ...live(
          moving.map((it) => it.id),
          MOVES[part.type] ?? 'Position',
        ),
        ...live(measuring.map((it) => it.id)),
        ...(ENDS.has(part.type) ? litresOf(building, equipment, part) : []),
        ...(HEATS.has(part.type) || getsRid(part, type) ? waterOf(building, equipment, part) : []),
        ...refrigerantOf(building, equipment, part),
      ],
    }
  })
  const steps = [...(cold ?? []), ...ofParts]
  if (points.some(({ name }) => name === 'frost-alarm')) {
    const live = points.filter(({ name }) => name === 'frost-alarm').map(liveOf)
    steps.push({ ...FROST, live })
  }
  return steps
}

const getsRid = ({ type: kind }: Pick<BodyPart, 'type'>, type: EquipmentType): boolean =>
  kind === 'heating-coil' && isDryCooler(type)

/** Whether the refrigerant leaves a cooler without having turned to liquid. */
function isAboveCritical(building: Building, equipment: string, { id, type }: BodyPart): boolean {
  if (type !== 'air-condenser') return false
  const passing = refrigerantIn(building).get(`${equipment}/${id}/refrigerant`)
  return passing !== undefined && placeAt(passing, 1).phase === 'supercritical'
}

/** What a part does in a plant with two steps. */
function inCo2Plant({ id, type: kind, paths }: BodyPart, { body }: EquipmentType) {
  if (kind === 'compressor') {
    const isFirst = body.some(
      (it) => it.type === kind && it.paths['refrigerant']?.from === paths['refrigerant']?.to,
    )
    return STEPS[isFirst ? 'first' : 'second']
  }
  if (id.startsWith('heat-recovery-valve')) return TO_HEAT_RECOVERY
  if (id.startsWith('extra-cooling-valve')) return TO_EXTRA_COOLING
  return IN_CO2_PLANT[id]
}

function textOf(part: BodyPart, type: EquipmentType): string {
  const { id, type: kind } = part
  const { sensors, actuators, body } = type
  const own = isCo2Plant(type) ? inCo2Plant(part, type) : undefined
  if (own !== undefined) return own
  if (kind === 'electric-heater' && isServerRack(type)) return SERVERS
  if (getsRid({ type: kind }, type)) return GETS_RID
  if (boreholesOf(type)) {
    if (kind === 'water-condenser') return COOLS_FURTHER
    if (kind === 'pump') return TO_THE_ROCK
  }
  if (kind === 'control-valve' && body.some((it) => COOLS.has(it.type))) return COLD_VALVE
  if (kind === 'damper') {
    const mover = actuators.find(({ moves }) => moves.includes(id))
    if (mover?.by.motor?.follows_room !== undefined) return ROOM_DAMPERS.follows
    if (sensors.some(({ measures }) => measures === 'room-co2')) return ROOM_DAMPERS.leads
  }
  return PARTS[kind] ?? ''
}

/** How much water passes a part now. */
function litresOf({ flows }: Building, equipment: string, { id, paths }: BodyPart): Live[] {
  const ways = Object.keys(paths).map((path) => `${equipment}/${id}/${path}` as const)
  const [first] = ways
  if (first === undefined || !ways.some((way) => flows.has(way))) return []
  const litres = `${formatNumber(litresIn(flows, ways) * 60, 1)} l/min`
  return [{ id: `${first}/flow`, name: 'Water', value: litres }]
}

/** How warm the water comes to a part, and how warm it leaves, on each way through it. */
function waterOf({ flows }: Building, equipment: string, { id, paths }: BodyPart): Live[] {
  const all = Object.keys(paths)
  return all.flatMap((path): Live[] => {
    const way = `${equipment}/${id}/${path}`
    const flow = flows.get(way)
    if (!flow) return []
    const name =
      path === 'air' ? 'Air' : all.length > 1 && path !== 'water' ? `${words(path)} water` : 'Water'
    return [
      { id: `${way}/start`, name: `${name} in`, value: formatTemperature(flow.start) },
      { id: `${way}/end`, name: `${name} out`, value: formatTemperature(flow.end) },
    ]
  })
}

/** What the refrigerant is where it enters a part and where it leaves, and the frost that it makes. */
function refrigerantOf(building: Building, equipment: string, { id }: BodyPart): Live[] {
  const way = `${equipment}/${id}/refrigerant`
  const passing = refrigerantIn(building).get(way)
  const frost = building.frost?.[`${equipment}/${id}`]
  const live = (end: string, share: number): Live[] => {
    if (!passing) return []
    const place = placeAt(passing, share)
    const state = REFRIGERANT[stateOf(place)].name
    // The pressure as a gauge shows it: above that of the air outside.
    const bar = formatNumber((place.pressure - ATMOSPHERE) / 100, 1)
    const value = `${state}, ${formatTemperature(place.temperature)}, ${bar} bar`
    return [{ id: `${way}/${end}`, name: words(end), value }]
  }
  return [
    ...live('in', 0),
    ...live('out', 1),
    ...(frost
      ? [{ id: `${way}/frost`, name: 'Frost', value: `${formatNumber(frost.mass, 2)} kg` } as const]
      : []),
  ]
}

/** The air outside, in kPa. */
const ATMOSPHERE = 101.325

const SWITCH = ['No', 'Yes'] as const

const liveOf = ({ id, name, range, values }: Point): Live => {
  const value = values.true_value ?? values.measured ?? values.commanded
  return { id, name: words(name), value: formatValue(value, range, SWITCH) }
}

const versionsOf = ({ id, range, values }: Point): Live[] => {
  const versions = [
    ['Commanded', values.commanded],
    ['True', values.true_value],
    ['Measured', values.measured],
  ] as const
  return versions.flatMap(([name, value]) =>
    value === undefined ? [] : [{ id, name, value: formatValue(value, range, SWITCH) }],
  )
}

/** The part that a sensor tells most about: the one it measures, or the one right before it. */
function partOf(
  { measures }: EquipmentType['sensors'][number],
  { body }: EquipmentType,
): BodyPart | undefined {
  if (typeof measures === 'string') return undefined
  const [measured] = Object.values(measures)
  if (!measured) return undefined
  const at = (end: 'from' | 'to') =>
    body.find(({ paths }) => Object.values(paths).some((path) => path?.[end] === measured.place))
  if (measured.part !== undefined) return body.find(({ id }) => id === measured.part)
  return at('to') ?? at('from')
}

import type { PointId } from '../../../shared/api'
import { type BodyPart, type EquipmentType, typeOf } from '../../equipment/type'
import type { Building } from '../../state/building'
import { type Point, pointsOf } from './points'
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
  'control-valve': 'A motor opens it for more heating water, and closes it for less.',
  'shut-off-valve': 'Lets all of the water through, or none. Only a hand can turn it.',
  'heat-source': 'Hot water comes from here, and returns when it has given off its heat.',
  'district-heating':
    'Hot water arrives from the network in the street. It is hottest when it is coldest outdoors.',
  'plate-heat-exchanger':
    'Thin steel plates pass heat from one water to the other, without mixing the two.',
  'flow-meter': 'Measures how much water passes. With both temperatures, that gives the heat.',
  pump: 'Keeps the water moving through the building.',
  'expansion-vessel': 'Takes up the extra water when it gets warmer and needs more room.',
  radiator: 'Warm water heats the metal, and the metal heats the room.',
  'electric-heater': 'Turns electricity into heat.',
  tank: 'Holds warm water for later. All of it has the same temperature.',
  custom: 'Your own program calculates what this part does.',
}

/** What a motor or a hand changes on a kind of part. */
const MOVES: Partial<Record<string, string>> = {
  damper: 'Open',
  'control-valve': 'Open',
  'shut-off-valve': 'Open',
  'heat-recovery-wheel': 'Speed',
  fan: 'Speed',
  pump: 'Speed',
  'electric-heater': 'Power',
}

/** What each kind of point is, for equipment of which only the points are known. */
const POINTS: Record<Point['kind'], string> = {
  sensor: 'A sensor. What it reports can be a little late or wrong, as with a real one.',
  actuator: 'Follows what it is asked for, but takes its time to get there.',
  setpoint: 'What the equipment is asked to hold. Others on the network can write to it.',
  status: 'What the equipment says about itself on the network.',
  physical: 'Only a hand in the building can change it.',
}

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
  if (!type || type.body.length === 0) {
    return points.map((point) => ({
      id: point.name,
      title: words(point.name),
      text: POINTS[point.kind],
      live: versionsOf(point),
    }))
  }

  const steps = type.body.map((part): Step => {
    const live = (names: readonly string[], title?: string): Live[] =>
      points
        .filter(({ name }) => names.includes(name))
        .map((point) => ({ ...liveOf(point), ...(title !== undefined && { name: title }) }))
    const moving = type.actuators.filter(({ moves }) => moves.includes(part.id))
    const measuring = type.sensors.filter((sensor) => partOf(sensor, type)?.id === part.id)
    return {
      id: part.id,
      title: words(part.id),
      text: PARTS[part.type] ?? '',
      live: [
        ...live(
          moving.map((it) => it.id),
          MOVES[part.type] ?? 'Position',
        ),
        ...live(measuring.map((it) => it.id)),
      ],
    }
  })
  if (points.some(({ name }) => name === 'frost-alarm')) {
    const live = points.filter(({ name }) => name === 'frost-alarm').map(liveOf)
    steps.push({ ...FROST, live })
  }
  return steps
}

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

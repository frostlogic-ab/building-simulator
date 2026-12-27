import { lengthOf, type Point, spacedEvenly } from '../scene/geometry'
import type { PlacedPart, Port, Way } from './model'
import type { BodyPart, EquipmentType } from './type'

/** The part of a weather station that measures each quantity outdoors. */
const OUTDOORS: Partial<Record<string, string>> = {
  'outdoor-temperature': 'weather-screen',
  'outdoor-humidity': 'weather-screen',
  'wind-speed': 'anemometer',
  sun: 'sun-sensor',
}

/**
 * Where a sensor is in its equipment, in the coordinates of `parts`, `ports` and `ways`. It follows from
 * what the sensor measures. `null` for one that measures the room.
 */
export function sensorPlace(
  { measures }: EquipmentType['sensors'][number],
  { body, connections }: EquipmentType,
  parts: readonly PlacedPart[],
  ports: Readonly<Partial<Record<string, Port>>>,
  ways: Readonly<Partial<Record<string, Way>>> = {},
): Point | null {
  if (typeof measures === 'string') {
    const instrument = parts.find(({ shape }) => shape === OUTDOORS[measures])
    return instrument?.made.object.position.toArray() ?? null
  }
  const [measured] = Object.entries(measures)
  if (!measured?.[1]) return null
  const [quantity, { part, place, height_percent: percent }] = measured
  const middleOf = (id: string | undefined, isGauge = false): Point | undefined => {
    // The casing shows no part of the body, so it must not be found for no part.
    const shown = parts.filter((it) => id !== undefined && it.part === id)
    const placed = shown.find(({ shape }) => (shape === 'gauge') === isGauge)
    return placed?.made.object.position.toArray()
  }

  if (percent !== undefined) {
    // In a tank, at the front of the layer that it measures
    const tank = parts.find((it) => it.part === part)
    if (!tank) return null
    const [x, y, z] = tank.made.object.position.toArray()
    const { height, width } = tank.made.extent
    return [x, y + (percent / 100 - 0.5) * height, z + width / 2]
  }

  if (part !== undefined) {
    // A gauge on the outside shows the same pressure.
    return (quantity === 'pressure-drop' && middleOf(part, true)) || (middleOf(part) ?? null)
  }

  const port = ports[place ?? '']?.at
  // A pipe is too thin for a place inside it, and it is joined to more than one part.
  if (port && connections.some(({ id, medium }) => id === place && medium === 'water')) return port
  const onPipe = refrigerantPipe(place, body, ways)
  // A pressure and a temperature in the same place are beside each other on the pipe.
  if (onPipe) return pointAlong(onPipe, BESIDE[quantity] ?? BESIDE.temperature)
  const next = (end: 'from' | 'to') =>
    middleOf(
      body.find(({ paths }) => Object.values(paths).some((path) => path?.[end] === place))?.id,
    )
  const [before, after] = [next('to') ?? port, next('from') ?? port]
  if (!before || !after) return before ?? after ?? null
  // The wheel reaches over two streams. The part after it is in the middle of only one.
  const height = next('from')?.[1] ?? before[1]
  return [(before[0] + after[0]) / 2, height, (before[2] + after[2]) / 2]
}

/**
 * The pipe with the refrigerant that is in a place between parts: what leaves the part before it, or
 * else what comes to the part after it. It begins at that part. `undefined` when no such pipe is drawn.
 */
function refrigerantPipe(
  place: string | undefined,
  body: readonly BodyPart[],
  ways: Readonly<Partial<Record<string, Way>>>,
): readonly Point[] | undefined {
  for (const [end, done] of [
    ['to', 1],
    ['from', 0],
  ] as const) {
    const pipes = body
      .filter(({ paths }) => paths['refrigerant']?.[end] === place)
      .flatMap(({ id }) => ways[`${id}/refrigerant`]?.branches ?? [])
      .filter((branch) => branch.done.every((it) => it === done))
      .map(({ route }) => route)
      .sort((a, b) => lengthOf(b) - lengthOf(a))
    if (pipes[0]) return done === 1 ? pipes[0] : pipes[0].toReversed()
  }
  return undefined
}

/**
 * How far from the part before it a sensor is on a pipe, in metres. Close to the part the pipe is in
 * plain sight, and further on it can be behind something else.
 */
const BESIDE: Readonly<Record<string, number>> & { temperature: number } = {
  'refrigerant-pressure': 0.25,
  temperature: 0.47,
}
/** On a short pipe, no sensor is further along it than this share. */
const FURTHEST = 0.65
/** How finely a pipe is divided to find a place on it. */
const STEPS = 200

function pointAlong(route: readonly Point[], metres: number): Point {
  const share = Math.min(FURTHEST, metres / lengthOf(route))
  return spacedEvenly(route, STEPS + 1)[Math.round(share * STEPS)] ?? [0, 0, 0]
}

import type { Equipment } from '../../shared/api'
import { cylinder, type Point, sphere, torus } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { Assembly, portAcross } from './assembly'
import type { EquipmentModel } from './model'
import { ALONG_Z, count, QUARTER } from './parts/shapes'
import type { EquipmentType } from './type'

const PIPE = 0.027
/** The feet, and how much lower than its radius each end is. */
const [FEET, FLAT] = [0.11, 0.34]
/** The water in it, as a part of its radius. */
const WATER = 0.62

/** Whether it stores water in layers, and nothing else. */
export const isBufferTank = ({ body }: EquipmentType): boolean =>
  body.length === 1 && body[0]?.type === 'layered-tank'

/**
 * A tank in dark insulation. When it is opened, the layers of the water can be seen: cold at the
 * bottom, and warmer at the top.
 */
export function createBufferTank(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const it = new Assembly(equipment, type, materials)
  const { still, doors, size } = it
  const [part] = type.body
  const wanted = equipment.sizes?.['height']?.value
  const height = size.height_m
  const r = Math.min(size.width_m, size.depth_m) / 2 - 0.1
  const end = r * FLAT
  const straight = Math.min(
    typeof wanted === 'number' ? wanted : height,
    height - FEET - 2 * end - 0.2,
  )
  const [low, high] = [FEET + end, FEET + end + straight]
  doors.add('dark', cylinder(r, straight, 56), [0, (low + high) / 2, 0])
  doors.add('dark', sphere(r, 48).scale(1, FLAT, 1), [0, high, 0])
  still.add('dark', sphere(r, 48).scale(1, FLAT, 1), [0, low, 0])
  for (const y of [low + 0.08, (low + high) / 2, high - 0.08]) {
    still.add('aluminium', torus(r * 1.004, 0.012), [0, y, 0], [QUARTER, 0, 0])
  }
  for (const i of count(3)) {
    const angle = (i / 3) * 2 * Math.PI + 0.5
    still.add('black', cylinder(0.03, 0.3, 12), [
      Math.cos(angle) * r * 0.72,
      0.15,
      Math.sin(angle) * r * 0.72,
    ])
  }
  it.mark('tank', { length: 2 * r, height: straight, width: 2 * r })
  // A thermometer in front, near the top and near the bottom
  for (const share of [0.15, 0.85]) {
    const at: Point = [0, low + straight * share, r + 0.012]
    still.add('steel', cylinder(0.05, 0.03, 28), at, ALONG_Z)
    still.add('white', cylinder(0.043, 0.034, 28), at, ALONG_Z)
    still.add('red', cylinder(0.006, 0.04, 10), at, ALONG_Z)
  }

  const water = { medium: 'water', radius: PIPE } as const
  for (const [index, [path, ends]] of Object.entries(part?.paths ?? {}).entries()) {
    if (!part || !ends) continue
    const [enters, leaves] = [ends.from, ends.to].map((id): Point => [
      portAcross(type.connections, id) * size.width_m,
      height,
      0,
    ]) as [Point, Point]
    // What comes from below rises, and what comes from above sinks.
    const isUp = index === 0
    const [bottom, top] = [low + 0.02, high - 0.02]
    const [first, last] = isUp ? [bottom, top] : [top, bottom]
    const way = `${part.id}/${path}`
    it.pipe(way, [enters, [enters[0], first, 0]], water, 0)
    const x = isUp ? -r * 0.18 : r * 0.18
    const z = isUp ? 0.1 : -0.1
    it.flow(
      way,
      [
        [x, first, z],
        [x, last, z],
      ],
      { medium: 'water', radius: r * WATER * 0.6 },
      [0, 1],
    )
    it.pipe(way, [[leaves[0], last, 0], leaves], water, 1)
    it.portOnTop(ends.from, enters, PIPE)
    it.portOnTop(ends.to, leaves, PIPE)
  }
  return it.build()
}

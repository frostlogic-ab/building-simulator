import type { Flow, Model } from '../../shared/api'
import type { EquipmentModel } from '../equipment/model'
import type { Point } from '../scene/geometry'
import type { Building } from '../state/building'
import type { Stream } from './streams'

/** From one stream of cold air to the next along the front of a cabinet, and how wide each is, in metres. */
const [APART, WIDE] = [0.55, 0.16]
/** How thick the layer of cold air is that falls out and lies on the floor, in metres. */
const THICK = 0.06
/** How much of the way to the temperature of the room the air has come where nobody sees it any more. */
const MIXED = 0.6

/** Where the cold air of a display case goes, and into which room. */
export interface Spills {
  /** The display case, by its id in the state of the core. */
  readonly case: string
  readonly room: string
}

/** The cold air that falls out of the cabinets and along the floor. It is there whatever passes now. */
export function spillStreams(
  models: readonly Pick<EquipmentModel, 'id' | 'spills'>[],
  { equipment }: Pick<Model, 'equipment'>,
): Stream[] {
  const roomOf = new Map(equipment.map(({ id, room }) => [id, room]))
  return models.flatMap(({ id, spills }) => {
    const room = roomOf.get(id)
    if (!spills || room === undefined) return []
    const { part, route, along, wide } = spills
    const count = Math.max(2, Math.round(wide / APART))
    return Array.from({ length: count }, (_, i): Stream => {
      const aside = ((i + 0.5) / count - 0.5) * wide
      return {
        flow: `${id}/${part}/air`,
        medium: 'air',
        route: route.map(([x, y, z]): Point => [x + along[0] * aside, y, z + along[2] * aside]),
        bend: 0.25,
        radius: WIDE,
        isFull: false,
        spreads: 'outwards',
        area: wide * THICK,
        spills: { case: `${id}/${part}`, room },
      }
    })
  })
}

/**
 * The cold air that falls out of a display case now. It leaves as cold as the air in the case, and mixes
 * with the air of the room on its way. `undefined` when the core says nothing of it.
 */
export function spillNow(
  { spills, flow }: Pick<Stream, 'spills' | 'flow'>,
  { cases, flows, roomTemperatures }: Pick<Building, 'cases' | 'flows' | 'roomTemperatures'>,
): Flow | undefined {
  const inside = flows.get(flow)
  const now = spills && cases?.[spills.case]
  if (!spills || !now || !inside) return undefined
  const start = inside.end
  const room = roomTemperatures.get(spills.room) ?? start
  return { flow: now.spill, start, end: start + (room - start) * MIXED }
}

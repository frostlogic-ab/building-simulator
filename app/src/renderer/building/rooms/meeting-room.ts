import type { RoomPlace } from '../../people/room'
import type { MaterialName } from '../../scene/materials'
import {
  bigScreen,
  chair,
  type Furniture,
  laptop,
  lifted,
  pendant,
  plant,
  rug,
  sideboard,
  table,
} from '../furniture'
import type { FurnitureSet, Space } from './set'

interface Look {
  chairs: MaterialName
  /** Under the table, and under everything if there is one. */
  rug: MaterialName
  carpet?: MaterialName
  screen: (width: number) => Furniture
}

/** One long table with chairs on both sides, and a screen that all can see. */
function furnishWithTable(space: Space, look: Look): RoomPlace[] {
  const { width, depth, random, put, hang, seat, visit } = space
  if (look.carpet) put(rug(look.carpet, width - 0.06, depth - 0.06), width / 2, depth / 2)
  const long = Math.min(4.6, Math.max(1.2, width - 2.8))
  const across = Math.min(1.3, Math.max(0.8, depth - 2.6))
  const [x, z] = [width / 2, depth > 6 ? depth * 0.6 : depth / 2]
  // On top of the carpet, or the two would flicker through each other.
  put(lifted(rug(look.rug, Math.min(width - 0.5, long + 0.7), across + 1.9), 0.008), x, z)
  put(table(long, across), x, z)
  const seats: RoomPlace[] = []
  const chairs = Math.max(1, Math.floor(long / 0.75))
  for (let i = 0; i < chairs; i++) {
    for (const side of [1, -1]) {
      const at = x - long / 2 + ((i + 0.5) * long) / chairs
      const turn = side > 0 ? Math.PI : 0
      put(chair(look.chairs), at, z + side * (across / 2 + 0.3), turn)
      seats.push(seat(at, z + side * (across / 2 + 0.28), turn, 'desk'))
      if (random() > 0.35) put(laptop, at, z + side * (across / 2 - 0.22))
    }
  }
  put(look.screen(width), width * 0.42, 0.4)
  visit(width * 0.42 + 0.9, 1.1, -0.9)
  const lamps = Math.max(1, Math.round(long / 1.7))
  for (let i = 0; i < lamps; i++) hang(pendant(0.96), x - long / 2 + ((i + 0.5) * long) / lamps, z)
  put(plant(0), width - 0.6, depth - 0.9, 0, 0.9)
  return seats
}

const isTooSmall = ({ width, depth }: Space) => width < 2.4 || depth < 2.6

export const meetingRoom: FurnitureSet = {
  furnish: (space) => {
    if (isTooSmall(space)) return []
    return furnishWithTable(space, {
      chairs: 'ochre',
      rug: 'felt',
      carpet: 'navy',
      screen: (width) => bigScreen(Math.min(2.4, width - 1), 1.3),
    })
  },
}

/** A longer table for more solemn meetings, with coffee at the wall. */
export const boardroom: FurnitureSet = {
  furnish: (space) => {
    if (isTooSmall(space)) return []
    const { width, depth, put, putAtWall, visit } = space
    const seats = furnishWithTable(space, {
      chairs: 'navy',
      rug: 'cream',
      carpet: 'navy',
      screen: (wide) => bigScreen(Math.min(2.6, wide - 1), 1.4),
    })
    if (depth > 6) {
      const at = putAtWall(sideboard(1.8), 'right', 1.8, 0.42)
      if (at) visit(at.x - 0.62, at.z, Math.PI / 2)
      put(plant(2), 0.6, 0.7, 1, 1.1)
      put(plant(1), width - 0.6, 0.7, 2, 0.9)
    }
    return seats
  },
}

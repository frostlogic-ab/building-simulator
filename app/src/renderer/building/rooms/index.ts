import { boardroom, meetingRoom } from './meeting-room'
import { coldRoom, freezerRoom } from './cold-room'
import { kitchen } from './kitchen'
import { office } from './office'
import { plantRoom } from './plant-room'
import { quietRoom } from './quiet-room'
import { reception } from './reception'
import { restaurant } from './restaurant'
import { serverRoom } from './server-room'
import type { FurnitureSet } from './set'
import { studio } from './studio'

/** The furniture by the `use` of a room in the building file. Add a new set here. */
export const FURNITURE_SETS: Readonly<Partial<Record<string, FurnitureSet>>> = {
  office,
  'meeting-room': meetingRoom,
  boardroom,
  studio,
  'quiet-room': quietRoom,
  reception,
  restaurant,
  kitchen,
  'server-room': serverRoom,
  'plant-room': plantRoom,
  'cold-room': coldRoom,
  'freezer-room': freezerRoom,
}

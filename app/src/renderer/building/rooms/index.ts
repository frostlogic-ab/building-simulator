import { coldRoom, freezerRoom } from './cold-room'
import { meetingRoom } from './meeting-room'
import { office } from './office'
import { plantRoom } from './plant-room'
import { quietRoom } from './quiet-room'
import { serverRoom } from './server-room'
import type { FurnitureSet } from './set'

/** The furniture by the `use` of a room in the building file. Add a new set here. */
export const FURNITURE_SETS: Readonly<Partial<Record<string, FurnitureSet>>> = {
  office,
  'meeting-room': meetingRoom,
  'quiet-room': quietRoom,
  'server-room': serverRoom,
  'plant-room': plantRoom,
  'cold-room': coldRoom,
  'freezer-room': freezerRoom,
}

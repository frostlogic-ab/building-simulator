import { bakery } from './bakery'
import { checkouts } from './checkouts'
import { boardroom, meetingRoom } from './meeting-room'
import { coldRoom, freezerRoom } from './cold-room'
import { kitchen } from './kitchen'
import { office } from './office'
import { plantRoom } from './plant-room'
import { quietRoom } from './quiet-room'
import { reception } from './reception'
import { restaurant } from './restaurant'
import { serverRoom } from './server-room'
import { coldAisle, shopFloor } from './shop-floor'
import type { FurnitureSet } from './set'
import { staffRoom } from './staff-room'
import { dryStorage, goodsReception } from './storage'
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
  checkouts,
  'shop-floor': shopFloor,
  'cold-aisle': coldAisle,
  'dry-storage': dryStorage,
  'goods-reception': goodsReception,
  bakery,
  'staff-room': staffRoom,
}

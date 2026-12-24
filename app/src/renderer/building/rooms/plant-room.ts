import { fireExtinguisher, partsShelf, workbench } from '../furniture'
import type { FurnitureSet } from './set'

/** What people who look after the equipment need. The equipment itself has most of the room. */
export const plantRoom: FurnitureSet = {
  isAlwaysLit: true,
  furnish: ({ putAtWall }) => {
    putAtWall(partsShelf, 'right', 1.6, 0.45)
    putAtWall(workbench, 'left', 1.6, 0.7)
    putAtWall(fireExtinguisher, 'right', 0.3, 0.2)
    return []
  },
}

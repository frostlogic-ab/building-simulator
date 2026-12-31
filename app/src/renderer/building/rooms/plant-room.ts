import { fireExtinguisher, partsShelf, stepladder, toolbox, workbench } from '../furniture'
import type { FurnitureSet } from './set'

/** What people who look after the equipment need. The equipment itself has most of the room. */
export const plantRoom: FurnitureSet = {
  isAlwaysLit: true,
  furnish: ({ width, depth, put, putAtWall, isFree }) => {
    putAtWall(partsShelf, 'right', 1.6, 0.45)
    const bench = putAtWall(workbench, 'left', 1.6, 0.7)
    putAtWall(fireExtinguisher, 'right', 0.3, 0.2)
    putAtWall(stepladder, 'left', 0.6, 0.6)
    // On the floor beside whoever works at the bench, where nothing else stands.
    if (bench && width > 3 && depth > 3) {
      const [x, z] = [bench.x + 0.75, bench.z + 0.35]
      if (isFree(x, z, 0.6, 0.4)) put(toolbox, x, z, 0.4)
    }
    return []
  },
}

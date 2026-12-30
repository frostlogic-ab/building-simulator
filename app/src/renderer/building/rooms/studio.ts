import { bookshelf, modelTable, pinboard, plant } from '../furniture'
import { putBenches } from './benches'
import type { FurnitureSet } from './set'

/** The back of the room, for drawings and models. */
const FOR_MODELS = 3.6

/** Where a project works together: desks in front, and drawings and a model at the back. */
export const studio: FurnitureSet = {
  furnish: (space) => {
    const { width, depth, put, putAtWall, seat, visit } = space
    const hasModels = width >= 3.4 && depth >= 7
    const behind = hasModels ? FOR_MODELS : 0
    const seats = putBenches(space, { width, behind, aisle: 0.7 })
    if (width > 2 && depth > 2) put(plant(1), 0.45, depth - 0.5, 1, 1.05)
    if (!hasModels) return seats
    const x = width / 2
    put(pinboard(Math.min(2.6, width - 1.2)), x, 0.45)
    visit(x - 0.5, 1.15, Math.PI)
    put(modelTable, x, 2.2)
    putAtWall(bookshelf(1.8, 2.1), 'left', 1.8, 0.36)
    return [...seats, seat(x + 0.35, 2.2 + 0.72, Math.PI, 'standing')]
  },
}

import { bookshelf, plant, roundTable, rug, sofa } from '../furniture'
import type { FurnitureSet } from './set'

/** Sofas, books and plants. */
export const quietRoom: FurnitureSet = {
  furnish: ({ width, depth, put, putAtWall, seat, visit }) => {
    if (width < 2.4 || depth < 2.6) return []
    const [x, z] = [width / 2, depth > 6 ? depth * 0.62 : depth / 2]
    const back = Math.max(0.5, z - 1.5)
    const long = Math.min(2.4, width - 1)
    put(rug('cream', Math.min(4, width - 0.4), Math.min(4, depth - 0.4)), x, z)
    put(sofa('sage', long), x, back)
    if (width > 4) put(sofa('rust', 1.2), Math.min(width - 0.6, x + 1.6), z + 0.7, -Math.PI / 2)
    put(roundTable(0.45), x - 0.2, z + 0.1)
    const books = putAtWall(bookshelf(2.4, 2.1), 'right', 2.4, 0.36)
    // Not where the plant beside it is.
    if (books) visit(books.x - 0.6, books.z + 0.75, Math.PI / 2)
    put(plant(1), 0.6, depth - 0.9, 1, 1.1)
    put(plant(2), width - 0.5, 0.8, 2, 1.2)
    const places = Math.max(1, Math.floor(long / 0.8 + 0.01))
    return Array.from({ length: places }, (_, i) =>
      seat(x - long / 2 + ((i + 0.5) * long) / places, back + 0.05, 0, 'sofa'),
    )
  },
}

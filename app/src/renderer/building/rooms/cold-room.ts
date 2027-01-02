import type { MaterialName } from '../../scene/materials'
import { coldShelf } from '../furniture'
import type { FurnitureSet } from './set'

/** The size of a shelf, and how far a row is from the next one. From the 3D design. */
const [WIDTH, DEPTH, ROW] = [2.8, 0.6, 2.55]
/** From the back wall to the first row, and from the front to the last one. */
const [FROM_BACK, FROM_FRONT] = [2, 3.4]
/** From one column of shelves to the next, in a wide room. */
const COLUMN = 3.9
/** Free on both sides, for whoever fetches something. */
const ASIDE = 0.6

/** Rows of shelves with goods in plain packages of these colours. */
const shelves = (goods: readonly MaterialName[], seed: number): FurnitureSet => ({
  furnish: ({ width, depth, put, isFree }) => {
    const wide = Math.min(WIDTH, width - ASIDE)
    if (wide < 0.8) return []
    const columns = Math.max(1, Math.floor(width / COLUMN))
    for (let i = 0, z = FROM_BACK; z <= Math.max(FROM_BACK, depth - FROM_FRONT); i++, z += ROW) {
      for (let column = 0; column < columns; column++) {
        const x = ((column + 0.5) * width) / columns
        if (isFree(x, z, wide, DEPTH)) put(coldShelf(wide, goods, seed + i + column), x, z)
      }
    }
    return []
  },
})

/** Vegetables, dairy and cooked food. */
export const coldRoom = shelves(['rust', 'filter', 'green', 'ochre', 'red', 'white'], 1)
/** Frozen food, in boxes. */
export const freezerRoom = shelves(['white', 'blue', 'filter', 'casing'], 11)

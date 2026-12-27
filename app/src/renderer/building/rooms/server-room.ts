import { rug, serverRack } from '../furniture'
import type { FurnitureSet } from './set'

const [RACK_WIDTH, RACK_DEPTH] = [0.62, 1]
/** From one row to the next: warm air on one side, cold air on the other. */
const ROW = 2.6
const SIDES = 0.9

/** Rows of racks, with room to walk around them. */
export const serverRoom: FurnitureSet = {
  isAlwaysLit: true,
  furnish: ({ width, depth, put, isFree }) => {
    put(rug('felt', width - 0.06, depth - 0.06), width / 2, depth / 2)
    const racks = Math.floor((width - 2 * SIDES) / RACK_WIDTH)
    // The front half is free for the cooling.
    const rows = Math.max(1, Math.floor((depth * 0.62) / ROW))
    if (racks < 1 || depth < RACK_DEPTH + 1.6) return []
    const places = Array.from({ length: rows * racks }, (_, i): [number, number] => [
      width / 2 + ((i % racks) - (racks - 1) / 2) * RACK_WIDTH,
      1.7 + Math.floor(i / racks) * ROW,
    ])
    // With servers that are equipment, others would only look as if they used electricity.
    if (places.every(([x, z]) => isFree(x, z, RACK_WIDTH, RACK_DEPTH))) {
      for (const [x, z] of places) put(serverRack, x, z)
    }
    return []
  },
}

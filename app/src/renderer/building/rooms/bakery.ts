import { ovens } from '../furniture'
import { bakersTable, boxesOnPallet, doughMixer, trayRack, TRAYS } from '../store-furniture'
import type { FurnitureSet } from './set'
import { putLoaves } from './stock'

const TABLE = { width: 4.6, depth: 1.1, apart: 3.2 }

/** Tables to shape the dough on, ovens at the back, and racks with trays of bread. */
export const bakery: FurnitureSet = {
  furnish: (space) => {
    const { width, depth, put, isClear, seat } = space
    if (width < 4 || depth < 4) return []
    for (let x = 1.6; x < width - 1.2; x += 2.3) {
      if (isClear(x, 0.45, 2, 1)) put(ovens, x, 0.42)
    }
    const wide = Math.min(TABLE.width, width - 4)
    const places = []
    for (let z = 3.6; z < depth - 1.6; z += TABLE.apart) {
      if (!isClear(width / 2, z, wide, TABLE.depth)) continue
      put(bakersTable(wide), width / 2, z)
      for (const aside of [-0.28, 0.22]) {
        const count = Math.round(wide / 0.45)
        putLoaves(space, [width / 2, z + aside], 0.93, { count, width: wide - 0.4 })
      }
      places.push(seat(width / 2 - wide / 4, z - 0.85, 0, 'working'))
      places.push(seat(width / 2 + wide / 4, z + 0.85, Math.PI, 'working'))
    }
    for (let z = 3; z < depth - 1; z += 1.2) {
      for (const x of [0.6, width - 0.6]) {
        if (!isClear(x, z, 0.7, 0.9)) continue
        put(trayRack, x, z)
        for (let i = 0; i < TRAYS.count - 1; i++) {
          putLoaves(space, [x, z], TRAYS.lowest + 0.01 + i * TRAYS.step, {
            count: 3,
            width: 0.72,
            length: 0.5,
            turn: Math.PI / 2,
          })
        }
      }
    }
    if (isClear(1.9, depth - 1.1, 0.9, 1)) put(doughMixer, 1.9, depth - 1.1)
    if (isClear(width - 2.3, depth - 1, 1.2, 0.8))
      put(boxesOnPallet(3, 0.2, 2), width - 2.3, depth - 1)
    return places.map((place) => ({ ...place, isCook: true }))
  },
}

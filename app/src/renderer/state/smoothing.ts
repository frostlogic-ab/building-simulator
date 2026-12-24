import type { PointId } from '../../shared/api'
import type { Building } from './building'

/** After a longer silence than this, in milliseconds, values do not crawl to where they are now. */
const LONGEST_MOVE = 250

interface Move {
  from: number
  to: number
}

/**
 * The true numbers of the building for the 3D view, such as positions and flows. The core sends
 * them about 20 times a second, and a screen shows 60 pictures or more. So each number moves evenly
 * from where it was shown to its newest value, in the time until the next message is expected.
 *
 * All times are in milliseconds, as from `performance.now()`.
 */
export class Smoothing {
  #moves = new Map<PointId, Move>()
  #start: number | undefined
  #duration = 0

  /**
   * Takes in the newest moment, which came at the time `now`. A recording with few samples may take
   * longer from one to the next.
   */
  update(building: Building, now: number, longest = LONGEST_MOVE): void {
    const moves = new Map<PointId, Move>()
    for (const [point, { true_value: to }] of building.points) {
      if (typeof to === 'number') moves.set(point, { from: this.at(point, now) ?? to, to })
    }
    this.#moves = moves
    this.#duration = Math.min(now - (this.#start ?? now), longest)
    this.#start = now
  }

  /** The true value to show at the time `now`. `undefined` when the point has no true number. */
  at(point: PointId, now: number): number | undefined {
    const move = this.#moves.get(point)
    if (!move || this.#start === undefined) return undefined
    const elapsed = now - this.#start
    if (elapsed >= this.#duration) return move.to
    return move.from + (move.to - move.from) * Math.max(elapsed / this.#duration, 0)
  }
}

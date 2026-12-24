/**
 * Numbers that look random, but are the same every time, so that a building always looks the same.
 * Each call gives one from `from` to `to`.
 */
export type Random = (from?: number, to?: number) => number

export function randomFrom(seed: number): Random {
  let state = seed
  return (from = 0, to = 1) => {
    state = (state * 16807) % 2147483647
    return from + (to - from) * (state / 2147483647)
  }
}

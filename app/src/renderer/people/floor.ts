/** A place on the floor, in metres to the right and towards the viewer, as in the plan. */
export type Spot2 = readonly [x: number, z: number]

/** What someone cannot walk through, seen from above. */
export interface Footprint {
  readonly from: Spot2
  readonly to: Spot2
}

/** The room that a person needs around the middle, in metres. */
export const BODY = 0.2
const CELL = 0.1
/** Nobody can be further from the middle of a cell than this and still be in it. */
const IN_CELL = 0.072
/** How far people who stand keep away from each other. */
const APART = [0.85, 0.6, 0.42] as const
/** Someone who walks by keeps this far from the middle of whoever stands there. */
const PAST = 0.45

const far = (a: Spot2, b: Spot2) => Math.hypot(b[0] - a[0], b[1] - a[1])

/** The same "random" number from 0 to 1 for the same place. */
const mixed = (x: number, z: number) => {
  const value = Math.sin(x * 127.1 + z * 311.7) * 43758.5453
  return value - Math.floor(value)
}

export const lengthOfPath = (path: readonly Spot2[]): number =>
  path.reduce((sum, point, i) => sum + far(path[i - 1] ?? point, point), 0)

/**
 * The floor of a room, with what stands on it. It knows where someone can stand, and finds the way
 * from one place to another. It knows nothing of offices, so any building can use it.
 */
export class Floor {
  private readonly columns: number
  private readonly rows: number
  /** 1 for each cell where a person would touch something. */
  private readonly taken: Uint8Array

  /** `people` are the places where someone may stand all the time. */
  constructor(
    private readonly area: Footprint,
    obstacles: readonly Footprint[],
    private readonly people: readonly Spot2[] = [],
  ) {
    const { from, to } = area
    this.columns = Math.max(1, Math.floor((to[0] - from[0]) / CELL))
    this.rows = Math.max(1, Math.floor((to[1] - from[1]) / CELL))
    this.taken = new Uint8Array(this.columns * this.rows)
    const reach = BODY + IN_CELL
    this.take({ from, to: [from[0], to[1]] }, reach)
    this.take({ from: [to[0], from[1]], to }, reach)
    this.take({ from, to: [to[0], from[1]] }, reach)
    this.take({ from: [from[0], to[1]], to }, reach)
    for (const it of obstacles) this.take(it, reach)
  }

  /** Whether someone can be there without touching anything. `own` is a place of people to forget. */
  isFree(at: Spot2, own?: Spot2): boolean {
    const cell = this.cellAt(at)
    if (cell === null || this.taken[cell] === 1) return false
    return this.people.every((it) => far(it, at) >= PAST || (own && far(it, own) < 0.01))
  }

  /**
   * The way from one place to another around everything on the floor, or `null` when there is none.
   * Both ends must be free. `own` is the place of who walks: nobody stands there meanwhile.
   */
  route(start: Spot2, end: Spot2, own?: Spot2): Spot2[] | null {
    if (!this.isFree(start, own) || !this.isFree(end, own)) return null
    const cells = this.search(start, end, own)
    if (!cells) return null
    const line = [start, ...cells.slice(1, -1).map((it) => this.middleOf(it)), end]
    return this.straighten(line, own)
  }

  /** So many places to stand, far from each other as long as there is room for that. */
  standing(count: number, others: readonly Spot2[]): Spot2[] {
    const found: Spot2[] = []
    const { from, to } = this.area
    for (const [i, apart] of [...APART, APART[2]].entries()) {
      // The last time around, the room is so full that furniture is in the way.
      const isFull = i === APART.length
      const grid: Spot2[] = []
      for (let x = from[0] + apart / 2; x < to[0]; x += apart) {
        for (let z = from[1] + apart / 2; z < to[1]; z += apart) grid.push([x, z])
      }
      grid.sort((a, b) => mixed(...a) - mixed(...b))
      for (const at of grid) {
        if (found.length >= count) return found
        if (!isFull && !this.isFree(at)) continue
        const near = isFull ? found : [...others, ...found]
        if (near.every((it) => far(it, at) >= apart - 0.01)) found.push(at)
      }
    }
    return found
  }

  private take({ from, to }: Footprint, reach: number): void {
    const [left, back] = this.area.from
    const first = (at: number, start: number) =>
      Math.max(0, Math.floor((at - reach - start) / CELL))
    const last = (at: number, start: number, count: number) =>
      Math.min(count - 1, Math.floor((at + reach - start) / CELL))
    for (let row = first(from[1], back); row <= last(to[1], back, this.rows); row++) {
      for (let column = first(from[0], left); column <= last(to[0], left, this.columns); column++) {
        const [x, z] = this.middleOf(row * this.columns + column)
        const dx = Math.max(from[0] - x, 0, x - to[0])
        const dz = Math.max(from[1] - z, 0, z - to[1])
        if (Math.hypot(dx, dz) < reach) this.taken[row * this.columns + column] = 1
      }
    }
  }

  private cellAt([x, z]: Spot2): number | null {
    const column = Math.floor((x - this.area.from[0]) / CELL)
    const row = Math.floor((z - this.area.from[1]) / CELL)
    if (column < 0 || row < 0 || column >= this.columns || row >= this.rows) return null
    return row * this.columns + column
  }

  private middleOf(cell: number): Spot2 {
    const [column, row] = [cell % this.columns, Math.floor(cell / this.columns)]
    return [this.area.from[0] + (column + 0.5) * CELL, this.area.from[1] + (row + 0.5) * CELL]
  }

  /** The cells on the shortest way (A*). */
  private search(start: Spot2, end: Spot2, own?: Spot2): number[] | null {
    const [first, goal] = [this.cellAt(start), this.cellAt(end)]
    if (first === null || goal === null) return null
    const { columns, rows } = this
    const cost = new Float64Array(columns * rows).fill(Infinity)
    const before = new Int32Array(columns * rows).fill(-1)
    const done = new Uint8Array(columns * rows)
    const [goalColumn, goalRow] = [goal % columns, Math.floor(goal / columns)]
    const left = (cell: number) =>
      Math.hypot((cell % columns) - goalColumn, Math.floor(cell / columns) - goalRow)
    const open = new Queue()
    cost[first] = 0
    open.add(first, left(first))
    for (let cell = open.next(); cell !== undefined; cell = open.next()) {
      if (cell === goal) {
        const way = [goal]
        for (let it = before[goal] ?? -1; it >= 0; it = before[it] ?? -1) way.unshift(it)
        return way
      }
      if (done[cell] === 1) continue
      done[cell] = 1
      const [column, row] = [cell % columns, Math.floor(cell / columns)]
      for (let dx = -1; dx <= 1; dx++) {
        for (let dz = -1; dz <= 1; dz++) {
          const [nextColumn, nextRow] = [column + dx, row + dz]
          if (nextColumn < 0 || nextRow < 0 || nextColumn >= columns || nextRow >= rows) continue
          const next = nextRow * columns + nextColumn
          if (done[next] === 1 || !this.isFree(this.middleOf(next), own)) continue
          const total = (cost[cell] ?? 0) + Math.hypot(dx, dz)
          if (total >= (cost[next] ?? 0)) continue
          cost[next] = total
          before[next] = cell
          open.add(next, total + left(next))
        }
      }
    }
    return null
  }

  /** Leaves out each point that can be passed in a straight line. */
  private straighten(line: readonly Spot2[], own?: Spot2): Spot2[] {
    const kept: Spot2[] = []
    for (let i = 0; i < line.length;) {
      const from = line[i]
      if (!from) break
      kept.push(from)
      let next = line.length - 1
      while (next > i + 1 && !this.isClear(from, line[next] ?? from, own)) next -= 1
      i = Math.max(next, i + 1)
    }
    return kept
  }

  private isClear(a: Spot2, b: Spot2, own?: Spot2): boolean {
    const steps = Math.ceil(far(a, b) / (CELL / 3))
    for (let i = 0; i <= steps; i++) {
      const share = i / Math.max(1, steps)
      const at: Spot2 = [a[0] + (b[0] - a[0]) * share, a[1] + (b[1] - a[1]) * share]
      if (!this.isFree(at, own)) return false
    }
    return true
  }
}

/** Gives back the one with the lowest number first (a binary heap). */
class Queue {
  private readonly heap: { cell: number; order: number }[] = []

  add(cell: number, order: number): void {
    const { heap } = this
    let i = heap.push({ cell, order }) - 1
    while (i > 0) {
      const parent = (i - 1) >> 1
      if (this.orderOf(parent) <= order) break
      this.swap(i, parent)
      i = parent
    }
  }

  next(): number | undefined {
    const { heap } = this
    const [first] = heap
    const last = heap.pop()
    if (!first || !last) return undefined
    if (heap.length === 0) return first.cell
    heap[0] = last
    for (let i = 0; ;) {
      const [a, b] = [2 * i + 1, 2 * i + 2]
      const child = this.orderOf(b) < this.orderOf(a) ? b : a
      if (this.orderOf(child) >= last.order) return first.cell
      this.swap(i, child)
      i = child
    }
  }

  private orderOf(i: number): number {
    return this.heap[i]?.order ?? Infinity
  }

  private swap(i: number, k: number): void {
    const [a, b] = [this.heap[i], this.heap[k]]
    if (!a || !b) return
    this.heap[i] = b
    this.heap[k] = a
  }
}

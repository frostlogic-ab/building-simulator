import type { BufferAttribute } from 'three/webgpu'

/**
 * A list for the graphics card that is made of the pieces of many things, for example the corners of
 * their triangles. Any of the things can be put in it, one after another, and the rest is not drawn.
 */
export class Chosen {
  readonly attribute: BufferAttribute
  private readonly starts: number[]

  /** `all` has the pieces of all things: `counts` of each thing, with `size` numbers in each piece. */
  constructor(
    Attribute: new (array: Uint32Array | Float32Array, size: number) => BufferAttribute,
    private readonly all: Uint32Array | Float32Array,
    counts: readonly number[],
    private readonly size = 1,
  ) {
    let end = 0
    this.starts = [0, ...counts.map((count) => (end += count * size))]
    this.attribute = new Attribute(all.slice().fill(0), size)
  }

  /** Puts these things in the list, from the piece `start` on. Returns the piece after the last one. */
  put(things: readonly number[], start = 0): number {
    const { all, starts, attribute, size } = this
    let end = start * size
    for (const thing of things) {
      const own = all.subarray(starts[thing], starts[thing + 1])
      attribute.array.set(own, end)
      end += own.length
    }
    if (end > start * size) {
      attribute.addUpdateRange(start * size, end - start * size)
      attribute.needsUpdate = true
    }
    return end / size
  }
}

export const isSame = (a: readonly number[], b: readonly number[]): boolean =>
  a.length === b.length && a.every((it, i) => it === b[i])

import { type BufferGeometry, PlaneGeometry } from 'three/webgpu'
import { box, cylinder, type Parts, type Point } from '../scene/geometry'
import { cellFor } from '../scene/words'
import type { Furniture } from './furniture'
import type { SignPlan, ViewSide } from './plan'

/** The height of a sign, as a share of its width. */
const HEIGHT = 0.25
const THICKNESS = 0.03

/** How a sign is turned to look to each side, in radians. */
export const TOWARDS: Readonly<Record<ViewSide, number>> = {
  front: 0,
  right: Math.PI / 2,
  back: Math.PI,
  left: -Math.PI / 2,
}

/** The words of a sign, that can be read from the front. */
export function wordsOn(text: string, width: number): BufferGeometry {
  const face = new PlaneGeometry(width, width * HEIGHT)
  const { left, right, bottom, top } = cellFor(text)
  const uv = face.getAttribute('uv')
  for (let i = 0; i < uv.count; i++) {
    uv.setXY(i, uv.getX(i) > 0.5 ? right : left, uv.getY(i) > 0.5 ? top : bottom)
  }
  return face
}

/** A sign around its middle, on two cords that go up to a ceiling so many metres above it. */
export const hangingSign = (text: string, width: number, above: number): Furniture => ({
  kind: `sign ${text} ${width.toFixed(2)} ${above.toFixed(2)}`,
  make: (add) => {
    add('dark', box(width, width * HEIGHT, THICKNESS), [0, 0, 0])
    add('sign', wordsOn(text, width), [0, 0, THICKNESS / 2 + 0.003])
    const cord = above - (width * HEIGHT) / 2
    if (cord <= 0) return
    for (const side of [-0.4, 0.4]) {
      add('black', cylinder(0.006, cord, 5), [side * width, above - cord / 2, 0])
    }
  },
})

/** A sign outside, which gives light in the dark. */
export function addSign(parts: Parts, { text, at, faces, width }: SignPlan): void {
  const turn = TOWARDS[faces]
  const before = (away: number): Point => [
    at[0] + Math.sin(turn) * away,
    at[1],
    at[2] + Math.cos(turn) * away,
  ]
  parts.add('dark', box(width, width * HEIGHT, 0.1), at, [0, turn, 0])
  parts.add('litSign', wordsOn(text, width), before(0.054), [0, turn, 0])
}

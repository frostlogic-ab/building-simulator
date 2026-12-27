import { box, cylinder, Parts, roundedBox, sphere, torus } from '../../scene/geometry'
import { keepApart } from '../../scene/paint'
import type { MakePart } from './part'
import { ALONG_X, count, QUARTER } from './shapes'

/** The size of one that moves 10 m³/h, in metres. The displacement decides how large it is. */
const DRAWN_FOR = 10
const [RADIUS, STRAIGHT] = [0.2, 0.36]

/** How far a running one shakes, in metres, and how fast, in radians a second. */
const [SHAKES, SHAKING] = [0.0015, 90]

/**
 * A closed steel shell with the compressor and its motor in it. It lies when it is wider than high,
 * and stands otherwise. The cold gas enters at `inlet`, and the hot gas leaves at `outlet`.
 */
export const makeCompressor: MakePart = ({ sizes, room }, materials) => {
  const lies = room.length > room.height
  const s = Math.min(
    ((sizes['displacement'] ?? DRAWN_FOR) / DRAWN_FOR) ** (1 / 3),
    Math.min(room.width, lies ? room.height : room.length) / (2 * RADIUS + 0.04),
  )
  const [r, straight] = [RADIUS * s, STRAIGHT * s]
  const still = new Parts()
  const shell = new Parts()
  const paint = lies ? 'blue' : 'black'
  const turn = lies ? ALONG_X : ([0, 0, 0] as const)
  const along = (at: number) => (lies ? ([at, 0, 0] as const) : ([0, at, 0] as const))
  shell.add(paint, cylinder(r, straight, 40), undefined, turn)
  for (const side of [-1, 1]) {
    const cap = sphere(r, 36).scale(1, lies ? 1 : 0.62, 1)
    shell.add(paint, cap, along((side * straight) / 2))
  }
  // The seam where both halves are welded together
  shell.add(
    'steel',
    torus(r * 1.005, 0.006 * s),
    undefined,
    lies ? [0, QUARTER, 0] : [QUARTER, 0, 0],
  )

  const low = lies ? -r : -straight / 2 - r * 0.62
  const foot = -r * 1.16 - (lies ? 0 : straight / 2 - r * 0.38)
  if (lies) {
    still.add('steel', box(straight * 1.1, 0.02 * s, r * 1.5), [0, foot, 0])
    for (const x of [-1, 1]) {
      still.add('steel', box(0.03 * s, r * 0.5, r * 1.1), [x * straight * 0.36, low * 0.92, 0])
    }
  } else {
    still.add('black', cylinder(r * 1.14, 0.03 * s, 40), [0, foot + 0.03 * s, 0])
  }
  for (const i of count(4)) {
    const [x, z] = [i % 2 === 0 ? -1 : 1, i < 2 ? -1 : 1]
    still.add('dark', cylinder(0.018 * s, 0.03 * s, 16), [
      x * (lies ? straight * 0.42 : r * 0.72),
      foot - 0.012 * s,
      z * r * (lies ? 0.6 : 0.72),
    ])
  }

  // The box where the cable goes in, and the plate with its data
  shell.add('dark', roundedBox(r * 0.85, r * 0.7, r * 0.45, 0.012 * s), [0, r * 0.15, r * 1.02])
  shell.add('aluminium', box(r * 0.4, r * 0.2, 0.003), [0, r * 0.15, r * 1.25])

  // The cold gas enters at the side of a standing one, and on top of one that lies.
  const top = lies ? r : straight / 2 + r * 0.62
  const stub = 0.05 * s
  const [inlet, outlet] = lies
    ? ([
        [-r * 0.6, top + stub, 0],
        [r * 0.7, top + stub, 0],
      ] as const)
    : ([
        [-r - stub, straight * 0.42, 0],
        [r * 0.25, top + stub, 0],
      ] as const)
  shell.add(
    'copper',
    cylinder(r * 0.2, 2.4 * stub, 20),
    lies ? [inlet[0], inlet[1] - stub, 0] : [inlet[0] + stub, inlet[1], 0],
    lies ? undefined : ALONG_X,
  )
  shell.add('copper', cylinder(r * 0.15, 2.4 * stub, 20), [outlet[0], outlet[1] - stub, 0])

  const object = still.build(materials)
  const shaking = shell.build(materials)
  shaking.name = 'shell'
  keepApart(shaking)
  object.add(shaking)
  let [time, speed] = [0, 0]
  const [length, height] = lies ? [straight + 2 * r, 2 * r] : [2 * r, straight + 1.24 * r]
  return {
    object,
    extent: { length, height, width: 2 * r },
    longerBy: 0,
    ports: { inlet, outlet },
    show: ({ position }, seconds) => {
      speed = position
      time = (time + seconds) % 10
      shaking.position.x = position > 0.01 && seconds > 0 ? Math.sin(time * SHAKING) * SHAKES : 0
    },
    get seen() {
      return speed > 0.01 ? 'running' : 'standing still'
    },
  }
}

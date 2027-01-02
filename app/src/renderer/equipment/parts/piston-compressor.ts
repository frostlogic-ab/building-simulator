import { Color, Mesh } from 'three/webgpu'
import { box, cylinder, Parts, roundedBox, sphere } from '../../scene/geometry'
import { keepApart } from '../../scene/paint'
import { addMoving, type MakePart } from './part'
import { ALONG_Z, count } from './shapes'

/** The displacement in m³/h of one that is as large as its room, and how wide that is, in metres. */
const [DRAWN_FOR, WIDE] = [23, 0.52]
/** Real ones differ more: the small ones would be hard to see. */
const GROWS = 0.2
/** How far a running one shakes, in metres, and how fast at full speed, in radians a second. */
const [SHAKES, SHAKING] = [0.0014, 90]

const [RUNS, RESTS, DARK] = [new Color(0x35ff8a), new Color(0xffb020), new Color(0x101010)]
/** The bar that shows the speed, in metres, for one that is drawn in full size. */
const BAR = { width: 0.15, height: 0.022 }

/**
 * A compressor with pistons, bolted together so that it can be repaired: two heads in the shape of a V
 * in front, and its motor behind them. On the box in front, a lamp is green while it runs, and a bar
 * shows how fast. The cold gas enters at `inlet`, and the hot gas leaves at `outlet`.
 */
export const makePistonCompressor: MakePart = ({ sizes, room, paint = 'blue' }, materials) => {
  const size = ((sizes['displacement'] ?? DRAWN_FOR) / DRAWN_FOR) ** GROWS
  const s = Math.min(room.length / WIDE, room.width) * Math.min(1, size)
  const shell = new Parts()
  shell.add(paint, roundedBox(0.36 * s, 0.3 * s, 0.5 * s, 0.05 * s), [0, 0, 0.12 * s])
  // The motor, and the cover behind it
  shell.add(paint, cylinder(0.17 * s, 0.42 * s, 28), [0, 0, -0.24 * s], ALONG_Z)
  shell.add('steel', cylinder(0.18 * s, 0.03 * s, 28), [0, 0, -0.46 * s], ALONG_Z)
  for (const i of count(6)) {
    const angle = (i / 6) * 2 * Math.PI
    const at = [Math.cos(angle) * 0.145 * s, Math.sin(angle) * 0.145 * s, -0.485 * s] as const
    shell.add('steel', cylinder(0.014 * s, 0.03 * s, 8), at, ALONG_Z)
  }
  // The heads, with their fins
  for (const side of [-1, 1]) {
    const lean = [0, 0, -side * 0.5] as const
    shell.add(
      paint,
      roundedBox(0.15 * s, 0.17 * s, 0.3 * s, 0.03 * s),
      [side * 0.12 * s, 0.21 * s, 0.12 * s],
      lean,
    )
    for (const i of count(4)) {
      const at = [side * (0.09 + i * 0.022) * s, (0.17 + i * 0.035) * s, 0.12 * s] as const
      shell.add('dark', box(0.16 * s, 0.01 * s, 0.28 * s), at, lean)
    }
  }
  // The box where the cable goes in
  const front = 0.5 * s
  shell.add('dark', roundedBox(0.22 * s, 0.17 * s, 0.14 * s, 0.02 * s), [0, 0.02 * s, 0.43 * s])
  const track = box((BAR.width + 0.01) * s, (BAR.height + 0.01) * s, 0.004 * s)
  const barY = -0.02 * s
  shell.add('black', track, [0, barY, front])

  const inlet = [0, 0.31 * s, 0.12 * s] as const
  const outlet = [0, 0.22 * s, -0.22 * s] as const
  shell.add('steel', cylinder(0.05 * s, 0.05 * s, 6), [0, 0.28 * s, inlet[2]])
  shell.add('copper', cylinder(0.035 * s, 0.16 * s, 20), [0, 0.24 * s, inlet[2]])
  shell.add('steel', cylinder(0.045 * s, 0.05 * s, 6), [0, 0.18 * s, outlet[2]])

  // It stands on rubber, so that the rack does not shake with it.
  const still = new Parts()
  const floor = -room.height / 2
  const under = -0.15 * s
  still.add('steel', box(0.4 * s, 0.02, 0.6 * s), [0, under - 0.008, 0.02 * s])
  for (const i of count(4)) {
    const [x, z] = [i % 2 === 0 ? -1 : 1, i < 2 ? -1 : 1]
    const high = Math.max(0.01, under - 0.018 - floor)
    const at = [x * 0.15 * s, floor + high / 2, (0.02 + z * 0.24) * s] as const
    still.add('black', cylinder(0.035 * s, high, 16), at)
  }

  const object = still.build(materials)
  const shaking = addMoving(object, 'shell', shell, materials)
  const lamp = new Mesh(sphere(Math.max(0.018, 0.026 * s), 16), materials.signal)
  lamp.name = 'lamp'
  lamp.position.set(0, 0.058 * s, front)
  // Its left end is at zero, so that it grows to the right.
  const bar = new Mesh(
    box(BAR.width * s, BAR.height * s, 0.004 * s).translate((BAR.width * s) / 2, 0, 0),
    materials.signal,
  )
  bar.name = 'speed'
  bar.position.set((-BAR.width * s) / 2, barY, front + 0.003 * s)
  bar.userData['signal'] = RUNS
  for (const it of [lamp, bar]) keepApart(it)
  object.add(lamp, bar)

  let [time, speed] = [0, 0]
  const show = (position: number, seconds: number, hasPower: boolean) => {
    speed = Math.min(1, Math.max(0, position))
    const isRunning = speed > 0.01
    time = (time + seconds * (0.4 + 0.6 * speed)) % 10
    shaking.position.x = isRunning && seconds > 0 ? Math.sin(time * SHAKING) * SHAKES : 0
    lamp.userData['signal'] = hasPower ? (isRunning ? RUNS : RESTS) : DARK
    bar.visible = isRunning
    bar.scale.x = Math.max(0.001, speed)
  }
  show(0, 0, true)
  return {
    object,
    extent: { length: WIDE * s, height: room.height, width: 1.03 * s },
    longerBy: 0,
    ports: { inlet, outlet },
    show: ({ position, status }, seconds) => {
      show(position, seconds, status !== 'dead')
    },
    get seen() {
      return speed > 0.01 ? `running at ${String(Math.round(speed * 100))} %` : 'standing still'
    },
  }
}

import { box, cylinder, Parts, torus } from '../../scene/geometry'
import { addMoving, type MakePart, Turning } from './part'
import { FAN_SPEED } from './fan'
import { ALONG_Z, count, ring } from './shapes'

const BLADES = 5
/** From the outside of its ring to the edge of the space for it. */
const RIM = 0.96

/** A flat fan in a ring, behind a guard of steel wire. It blows to the front. */
export const makeAxialFan: MakePart = ({ room }, materials) => {
  const r = (Math.min(room.length, room.height) / 2) * RIM
  const deep = Math.min(0.12, r * 0.24, room.width)
  const still = new Parts()
  still.add('black', ring(r * 0.94, r, deep, 48), undefined, [0, Math.PI / 2, 0])
  const front = deep / 2
  still.add('steel', torus(r, r * 0.035), [0, 0, front])
  for (const i of count(4)) {
    still.add('steel', torus(((i + 1) * r) / 5, r * 0.009), [0, 0, front + r * 0.05])
  }
  for (const i of count(4)) {
    const bar = box(2 * r, r * 0.016, r * 0.016)
    still.add('steel', bar, [0, 0, front + r * 0.045], [0, 0, (i * Math.PI) / 4])
  }
  // The motor hangs behind the wheel.
  still.add('dark', cylinder(r * 0.2, deep * 0.7, 24), [0, 0, -deep * 0.55], ALONG_Z)

  const wheel = new Parts()
  wheel.add('black', cylinder(r * 0.19, deep * 0.5, 24), undefined, ALONG_Z)
  for (const i of count(BLADES)) {
    const angle = (i / BLADES) * 2 * Math.PI
    const at = [Math.cos(angle) * r * 0.54, Math.sin(angle) * r * 0.54, 0] as const
    // It leans, or it would move no air.
    const blade = box(r * 0.72, r * 0.36, r * 0.025).rotateX(0.42)
    wheel.add('galvanised', blade, at, [0, 0, angle])
  }
  const object = still.build(materials)
  const spinning = new Turning(
    addMoving(object, 'fan-wheel', wheel, materials),
    'z',
    // A large one turns slower.
    FAN_SPEED * Math.min(1, 0.35 / r) ** 0.5,
  )
  return {
    object,
    extent: { length: 2 * r, height: 2 * r, width: deep },
    longerBy: 0,
    ports: {},
    show: ({ position }, seconds) => {
      spinning.turn(position, seconds)
    },
    get seen() {
      return spinning.seen
    },
  }
}

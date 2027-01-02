import { Color, Mesh } from 'three/webgpu'
import { box, cylinder, Parts, sphere, torus } from '../../scene/geometry'
import { keepApart } from '../../scene/paint'
import { type MakePart, stillPart } from './part'
import { ALONG_X, ALONG_Z, count } from './shapes'

/** How long it is, for its radius. */
const SLENDER = 6.4
/** From the shell to the end of a pipe on it, in metres. */
const STUB = 0.03
/** From this radius on, in metres, it has a long glass that shows all of its height. */
const LARGE = 0.15
/** The radius of the liquid in that glass, in metres, and its colour in the 3D design. */
const GLASS = 0.015
const LIQUID = new Color(0x3f8fd8)

/**
 * A steel tank that lies, where liquid refrigerant waits. What has condensed enters on the right, and
 * the liquid leaves on the left from below. A small window in front shows whether there is any. A large
 * one has a glass pipe there, where the liquid stands as high as in the tank.
 */
export const makeReceiver: MakePart = ({ sizes, room }, materials) => {
  // The volume of a cylinder with this shape, in litres
  const volume = (sizes['volume'] ?? 10) / 1000
  const wanted = (volume / (Math.PI * SLENDER)) ** (1 / 3)
  const r = Math.min(wanted, room.length / SLENDER, room.height / 2.1, room.width / 2.1)
  const straight = r * SLENDER - 2 * r
  const parts = new Parts()
  parts.add('steel', cylinder(r, straight, 40), undefined, ALONG_X)
  for (const side of [-1, 1]) {
    parts.add('steel', sphere(r, 32), [(side * straight) / 2, 0, 0])
    const band = [side * straight * 0.32, 0, 0] as const
    parts.add('frame', torus(r * 1.02, r * 0.06), band, [0, Math.PI / 2, 0])
    parts.add('frame', box(r * 0.3, r * 0.7, r * 1.5), [band[0], -r * 1.05, 0])
  }
  const isLarge = r >= LARGE
  if (!isLarge) {
    // The glass where one sees the liquid
    parts.add('brass', cylinder(r * 0.3, r * 0.24, 24), [0, 0, r], ALONG_Z)
    parts.add('dark', cylinder(r * 0.2, r * 0.27, 24), [0, 0, r], ALONG_Z)
  }

  const end = straight / 2 + r
  for (const side of [-1, 1]) {
    parts.add('brass', cylinder(r * 0.24, 2 * STUB, 6), [side * end, 0, 0], ALONG_X)
  }
  const ports = { inlet: [end + STUB, 0, 0], outlet: [-end - STUB, 0, 0] } as const
  const extent = { length: 2 * end, height: 2 * r, width: 2 * r }
  if (!isLarge) return { ...stillPart(parts.build(materials), extent), ports }

  // The glass pipe joins the tank close to its bottom and to its top.
  const [x, front, tall] = [0, r + 0.055, 1.8 * r]
  for (const side of [-1, 1]) {
    const y = (side * tall) / 2
    parts.add('brass', box(0.045, 0.045, 0.045), [x, y, front])
    parts.add('brass', cylinder(0.011, front, 12), [x, y, front / 2], ALONG_Z)
  }
  parts.add('white', box(0.066, tall - 0.05, 0.003), [x, 0, front - 0.03])
  for (const i of count(9)) {
    const long = i % 4 === 0 ? 0.016 : 0.009
    const y = (i / 8 - 0.5) * (tall - 0.05)
    parts.add('dark', box(long, 0.002, 0.001), [x + 0.025, y, front - 0.028])
  }
  parts.add('acrylic', cylinder(GLASS * 1.35, tall, 20), [x, 0, front])
  const object = parts.build(materials)
  // It shines a little, so that it can be seen in the glass, and grows from its lower end.
  const liquid = new Mesh(cylinder(GLASS, tall, 16).translate(0, tall / 2, 0), materials.signal)
  liquid.name = 'liquid'
  liquid.userData['signal'] = LIQUID
  liquid.position.set(x, -tall / 2, front)
  keepApart(liquid)
  object.add(liquid)
  let shown = 0
  const fill = (level: number) => {
    shown = Math.min(1, Math.max(0, level))
    liquid.scale.y = Math.max(0.001, shown)
  }
  fill(0)
  return {
    object,
    extent,
    longerBy: 0,
    ports,
    show: ({ level }) => {
      if (level !== undefined) fill(level)
    },
    get seen() {
      return `${String(Math.round(shown * 100))} % full of liquid`
    },
  }
}

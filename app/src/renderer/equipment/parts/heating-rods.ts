import { Color, Mesh } from 'three/webgpu'
import { box, cylinder, Parts } from '../../scene/geometry'
import type { MakePart } from './part'
import { count } from './shapes'

const [RODS, RADIUS] = [3, 0.007]
const [COLD, HOT] = [new Color(0x2a2f34), new Color('#ff5a1e')]

/** Rods below the fins of an evaporator. They glow while they melt its frost. */
export const makeHeatingRods: MakePart = ({ room }, materials) => {
  const { length, width } = room
  const still = new Parts()
  for (const side of [-1, 1]) {
    still.add('galvanised', box(0.01, 0.035, width), [side * (length / 2 - 0.02), 0, 0])
  }
  const object = still.build(materials)
  const colour = COLD.clone()
  for (const i of count(RODS)) {
    const rod = new Mesh(cylinder(RADIUS, length - 0.03, 10).rotateZ(Math.PI / 2), materials.signal)
    rod.position.z = ((i + 0.5) / RODS - 0.5) * width
    rod.userData['signal'] = colour
    object.add(rod)
  }
  let power = 0
  return {
    object,
    extent: { length, height: 0.035, width },
    longerBy: 0,
    ports: {},
    show: ({ position }) => {
      power = position
      colour.lerpColors(COLD, HOT, Math.min(1, position))
    },
    get seen() {
      return power > 0.01 ? 'glowing' : 'off'
    },
  }
}

import { Color, Mesh } from 'three/webgpu'
import { cylinder, Parts, sphere } from '../../scene/geometry'
import type { MakePart } from './part'
import { ALONG_Z } from './shapes'

/** In metres. A smaller one would be left out of the picture when all of a rack is seen. */
const RADIUS = 0.02
const [LIT, DARK] = [new Color(0x35ff8a), new Color(0x1d2b33)]

/** A small green lamp on a panel, which is lit while its part runs. */
export const makeLamp: MakePart = (_request, materials) => {
  const ring = new Parts().add('steel', cylinder(RADIUS * 1.3, 0.006, 24), undefined, ALONG_Z)
  const object = ring.build(materials)
  const lamp = new Mesh(sphere(RADIUS, 16), materials.signal)
  lamp.name = 'lamp'
  lamp.scale.z = 0.7
  lamp.position.z = 0.003
  object.add(lamp)
  const light = (isLit: boolean) => {
    lamp.userData['signal'] = isLit ? LIT : DARK
  }
  light(false)
  return {
    object,
    extent: { length: 2 * RADIUS, height: 2 * RADIUS, width: RADIUS },
    longerBy: 0,
    ports: {},
    show: ({ position, status }) => {
      light(position > 0.01 && status !== 'dead')
    },
    // The part that it belongs to says the same.
    seen: '',
  }
}

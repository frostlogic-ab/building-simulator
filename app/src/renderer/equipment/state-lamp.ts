import { Color, Mesh } from 'three/webgpu'
import { type Point, sphere } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { type CabinetState, LAMP_WORDS, LAMPS } from './cold-goods'

/** How often a second the lamp blinks when goods are too warm. */
const BLINKS = 1.2

/** The lamp that tells how a cabinet or the cooler of a cold room is: see `LAMPS`. */
export class StateLamp {
  readonly object: Mesh
  private readonly colour = new Color()
  private state: CabinetState = 'no-power'
  private time = 0

  constructor(at: Point, materials: Materials, radius = 0.017) {
    this.object = new Mesh(sphere(radius, 12), materials.signal)
    this.object.name = 'lamp'
    this.object.position.set(...at)
    this.object.userData['signal'] = this.colour
  }

  show(state: CabinetState, seconds: number): void {
    this.state = state
    this.time += seconds
    const isTooWarm = state === 'too-warm' || state === 'off-too-warm'
    this.colour.set(LAMPS[state])
    // It blinks too, for those who cannot tell its colour. While time stands still, it does not.
    if (isTooWarm && seconds > 0 && (this.time * BLINKS) % 1 > 0.6) this.colour.multiplyScalar(0.15)
  }

  get inWords(): string {
    return `lamp ${LAMP_WORDS[this.state]}`
  }
}

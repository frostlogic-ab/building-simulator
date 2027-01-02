import { Group, InstancedMesh, Matrix4, Quaternion, Vector3 } from 'three/webgpu'
import { randomFrom } from '../building/random'
import { box, cylinder, Parts, type Point, sphere } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { keepApart } from '../scene/paint'
import { DEFROST } from './cold-goods'
import type { Extent } from './parts/part'
import { count } from './parts/shapes'

/** The drops under the coil, and how long one falls, in seconds. */
const [DROPS, FALLS] = [26, 0.55]
/** So long after the last water has left the coil, it still runs in the tray, in seconds. */
const RUNS_ON = 2.5
/** As much water as this, in g/s, runs off all of the coil. An electric defrost melts about so much. */
const RUNS_ALL = 2
/** Less than this, in g/s, is dew that nobody would see run. */
const RUNS_LEAST = 0.02
/** How much water runs while the coil drips, as a share of what runs while it melts. */
const DRIPS = 0.35

/** What catches the water under a coil: its height and its middle, and how far it reaches from front to back. */
export interface Tray {
  readonly y: number
  readonly z: number
  readonly deep: number
  /** Where the water leaves it, downwards. */
  readonly drain: readonly [x: number, z: number]
}

/** The water that runs off the coil: drops under the coil, a film in the tray, and what drains. */
export class MeltWater {
  readonly object = new Group()
  /** How much runs, from 0 to 1. */
  runs = 0
  private readonly drops: InstancedMesh | undefined
  private readonly film: Group
  private time = 0
  private readonly starts: readonly (readonly [x: number, z: number, at: number])[]
  private readonly high: number

  constructor(
    coil: { readonly at: Point; readonly room: Extent },
    private readonly tray: Tray,
    materials: Materials,
  ) {
    const random = randomFrom(11)
    this.high = coil.at[1] - coil.room.height / 2 - tray.y
    this.starts = count(DROPS).map(() => [
      coil.at[0] + random(-0.48, 0.48) * coil.room.length,
      coil.at[2] + random(-0.45, 0.45) * coil.room.width,
      random(),
    ])
    const drop = new Parts().add('water', sphere(0.007, 8))
    const [drops] = drop.repeat(
      materials,
      this.starts.map(() => new Matrix4()),
    )
    this.drops = drops instanceof InstancedMesh ? drops : undefined
    const film = new Parts()
    film.add('water', box(coil.room.length, 0.005, tray.deep - 0.02), [
      coil.at[0],
      tray.y + 0.006,
      tray.z,
    ])
    const [x, z] = tray.drain
    film.add('water', cylinder(0.009, tray.y, 8), [x, tray.y / 2, z])
    this.film = film.build(materials)
    this.object.name = 'melted-frost'
    if (drops) this.object.add(drops)
    this.object.add(this.film)
    this.object.visible = false
    this.object.traverse((child) => {
      child.castShadow = false
      child.frustumCulled = false
    })
    keepApart(this.object)
  }

  /**
   * Lets as much water run as the core says, in g/s, and a little while it says that the coil drips.
   * `pace` is how long the last water has had to run away.
   */
  run(drains: number, defrost: number, seconds: number, pace: number): void {
    const dripping = Math.round(defrost) === DEFROST.dripping ? DRIPS : 0
    // The root, so that little water can be seen too.
    const melted = drains < RUNS_LEAST ? 0 : Math.sqrt(Math.min(1, drains / RUNS_ALL))
    this.runs = Math.max(dripping, melted, this.runs - pace / RUNS_ON)
    this.object.visible = this.runs > 0.01
    if (!this.object.visible) return
    this.time += seconds
    const { drops, high, tray } = this
    if (!drops) return
    const [at, turn, size, place] = [new Vector3(), new Quaternion(), new Vector3(), new Matrix4()]
    this.starts.forEach(([x, z, start], i) => {
      const share = (this.time / FALLS + start) % 1
      const isThere = i < DROPS * this.runs
      at.set(x, tray.y + high * (1 - share * share), z)
      drops.setMatrixAt(i, place.compose(at, turn, size.setScalar(isThere ? 1 : 0)))
    })
    drops.instanceMatrix.needsUpdate = true
  }
}

import { Box3, Vector3 } from 'three/webgpu'
import type { Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import type { Stage } from '../scene/stage'
import type { Building } from '../state/building'
import type { Store } from '../state/store'
import { Installation } from './installation'
import type { Readings } from './model'

/** From where a piece of equipment is looked at: to the right, up and to its front. */
const VIEW = [-0.22, 0.27, 1] as const

/** Keeps the equipment on the stage as it is in the building: what there is, and how it moves. */
export class EquipmentView {
  readonly installation: Installation
  /** Says in words what can be seen, for those who cannot see it. */
  readonly description = document.createElement('p')

  constructor(
    private readonly stage: Stage,
    materials: Materials,
    private readonly store: Store,
  ) {
    this.installation = new Installation(materials)
    this.description.id = 'equipment-in-3d'
    this.description.className = 'visually-hidden'
    stage.onFrame((seconds) => {
      this.tick(seconds)
    })
  }

  /** Builds the equipment again when it, a size of it or a connection has changed. */
  update({ model }: Building): void {
    const { installation, stage } = this
    if (!installation.differsFrom(model)) return
    stage.remove(installation.object)
    installation.build(model)
    this.tick(0)
    stage.add(installation.object)
  }

  /** The space that all equipment takes on the stage. */
  get bounds(): Box3 {
    return new Box3().setFromObject(this.installation.object)
  }

  /** Flies to a piece of equipment, and looks at its front. */
  lookAt(id: string): void {
    const model = this.installation.get(id)
    if (!model) return
    const { object } = model
    object.updateWorldMatrix(true, false)
    const direction: Point = new Vector3(...VIEW).transformDirection(object.matrixWorld).toArray()
    this.stage.rig.flyTo(new Box3().setFromObject(object), direction)
  }

  private tick(seconds: number): void {
    const { building, status } = this.store
    if (!building) return
    const now = performance.now()
    const readings: Readings = {
      number: (point) => this.store.smoothed(point, now),
      isOn: (point) => {
        const values = building.points.get(point)
        return (values?.true_value ?? values?.measured) === true
      },
    }
    const isMoving = status === 'running' && !standsStill(building)
    this.installation.update(readings, isMoving ? seconds : 0)
    const text = this.installation.describe()
    if (this.description.textContent !== text) this.description.textContent = text
  }
}

/** While the time of the building stands still, so does everything in it. */
function standsStill({ mode, programs }: Building): boolean {
  if (mode.type === 'paused' || mode.type === 'step') return true
  return programs.some(
    ({ state }) => state === 'waiting-to-connect' || state === 'waiting-for-answer',
  )
}

import { Box3, type Object3D, Vector3 } from 'three/webgpu'
import { type Look, setFaint } from '../scene/fade'
import type { Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import type { Stage } from '../scene/stage'
import type { Building } from '../state/building'
import type { Store } from '../state/store'
import type { SystemId } from '../ui/systems'
import { Installation } from './installation'
import type { Readings } from './model'
import { TYPES } from './type'

/** From where a piece of equipment is looked at: to the right, up and to its front. */
const VIEW = [-0.22, 0.27, 1] as const

/** How much of its glass is left out where the equipment is not what the user looks at. */
const EQUIPMENT_FAINT = 0.6

/** Keeps the equipment on the stage as it is in the building: what there is, and how it moves. */
export class EquipmentView {
  readonly installation: Installation
  /** Says in words what can be seen, for those who cannot see it. */
  readonly description = document.createElement('p')

  private system: SystemId = 'all'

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
    this.fade(stage.fades.set.bind(stage.fades))
  }

  /** Lets what does not belong to the system fade like glass. */
  setSystem(system: SystemId): void {
    if (system === this.system) return
    this.system = system
    this.fade(this.stage.fades.fade.bind(this.stage.fades))
  }

  /** Whether anything in the building can move now. */
  get isMoving(): boolean {
    const { building, status } = this.store
    return building !== undefined && status === 'running' && !standsStill(building)
  }

  private fade(how: (group: Object3D, look: Look) => void): void {
    const { system, installation } = this
    const { connections } = installation
    const medium = ({ air: 'air', heat: 'water' } as Partial<Record<SystemId, string>>)[system]
    const isOne = medium !== undefined || system === 'temp'
    for (const { id, type } of this.store.building?.model.equipment ?? []) {
      const object = installation.get(id)?.object
      const belongs = TYPES[type]?.connections.some((it) => it.medium === medium) ?? false
      if (!object) continue
      how(object, isOne && !belongs ? 'glass' : 'solid')
      // It has many parts inside each other.
      setFaint(object, EQUIPMENT_FAINT)
    }
    if (!connections) return
    // Glass ducts show the air in them. The pipes are cut open for that.
    how(connections.ducts, isOne ? 'glass' : 'solid')
    how(connections.pipes, isOne && system !== 'heat' ? 'glass' : 'solid')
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
    const { building } = this.store
    if (!building) return
    const now = performance.now()
    const readings: Readings = {
      number: (point) => this.store.smoothed(point, now),
      isOn: (point) => {
        const values = building.points.get(point)
        return (values?.true_value ?? values?.measured) === true
      },
    }
    this.installation.update(readings, this.isMoving ? seconds : 0)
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

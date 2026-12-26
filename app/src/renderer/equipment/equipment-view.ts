import { type Object3D, Vector3 } from 'three/webgpu'
import { setFaint } from '../scene/fade'
import type { Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import type { Target } from '../scene/pick'
import type { Stage } from '../scene/stage'
import type { Building } from '../state/building'
import type { Store } from '../state/store'
import { holdsTime } from '../ui/programs'
import { equipmentIn, type SystemId } from '../ui/systems'
import { Installation } from './installation'
import type { EquipmentModel, Readings } from './model'
import { litresIn, tapWaterOf } from './tap-water'
import { typeOf } from './type'

/** From where a piece of equipment is looked at: to the right, up and to its front. */
const VIEW = [-0.22, 0.27, 1] as const
/** The same for what hangs from the ceiling, which would hide it from above. The camera goes no lower. */
const VIEW_FROM_BELOW = [-0.15, -0.045, 1] as const
/** Something as small as a room unit still has some of its surroundings in the picture. */
const CLOSEST = 1.4
/** The room for the values of the sensors on both sides, in CSS pixels. */
const BESIDE = 150

/** How much of its glass is left out where the equipment is not what the user looks at. */
const EQUIPMENT_FAINT = 0.6

/** Keeps the equipment on the stage as it is in the building: what there is, and how it moves. */
export class EquipmentView {
  readonly installation: Installation
  /** Says in words what can be seen, for those who cannot see it. */
  readonly description = document.createElement('p')
  /** What can be chosen in the picture. */
  targets: readonly Target[] = []
  private selected: string | null = null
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
    stage.onCut(() => {
      this.installation.turnBack()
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
    const rooms = new Map(model.equipment.map(({ id, room }) => [id, room]))
    this.targets = installation.all.map(({ id, name, bounds }) => ({
      kind: 'equipment',
      id,
      name,
      box: bounds,
      room: rooms.get(id),
    }))
    // Equipment has many parts inside each other.
    for (const { object } of installation.all) setFaint(object, EQUIPMENT_FAINT)
    this.fade()
    stage.fades.finish(installation.object)
  }

  get(id: string): EquipmentModel | undefined {
    return this.installation.get(id)
  }

  /** Opens a piece of equipment, and turns all to glass that is not connected to it. */
  select(id: string | null): void {
    this.selected = id
    this.fade()
  }

  /** Lets what does not belong to the system fade like glass, while nothing is selected. */
  setSystem(system: SystemId): void {
    if (system === this.system) return
    this.system = system
    this.fade()
  }

  /** Whether anything in the building can move now. */
  get isMoving(): boolean {
    const { building, status } = this.store
    const isShown = status === 'running' || status === 'replay'
    return building !== undefined && isShown && !standsStill(building)
  }

  /** Flies to a piece of equipment, and looks at its front. */
  lookAt(id: string): void {
    const model = this.installation.get(id)
    if (!model) return
    const { object, bounds, sensors } = model
    const { building } = this.store
    const hangs = building && typeOf(building.model, id)?.look.below_ceiling_m !== undefined
    object.updateWorldMatrix(true, false)
    const direction: Point = new Vector3(...(hangs ? VIEW_FROM_BELOW : VIEW))
      .transformDirection(object.matrixWorld)
      .toArray()
    const beside = sensors.length > 0 ? BESIDE : 0
    this.stage.rig.flyTo(bounds, direction, { beside, closest: CLOSEST })
  }

  private fade(): void {
    const { installation, selected } = this
    const { fades } = this.stage
    const model = selected === null ? undefined : installation.get(selected)
    if (!model) {
      fades.fadeAllBut(this.inSystem(), installation.object)
      return
    }
    fades.fadeAllBut(installation.connectedTo(model.id), installation.object)
    if (model.doors) fades.fade(model.doors, 'glass')
  }

  /** What stays solid while the user looks at the system. */
  private inSystem(): Object3D[] {
    const { installation, system } = this
    const { building } = this.store
    if (system === 'temp') return []
    if (!building || !['air', 'heat', 'water'].includes(system)) return [installation.object]
    const belongs = new Set(equipmentIn(building, system))
    const equipment = installation.all.filter(({ id }) => belongs.has(id))
    // Glass ducts show the air in them. The pipes are cut open for that.
    const { connections: ofTaps } = tapWaterOf(building.model)
    const pipes = building.model.connections.filter(
      ({ id, medium }) => medium === 'water' && ofTaps.has(id) === (system === 'water'),
    )
    const drawn = installation.connections?.object.children ?? []
    return [
      ...equipment.map(({ object }) => object),
      ...(system === 'air' ? [] : drawn.filter(({ name }) => pipes.some(({ id }) => id === name))),
    ]
  }

  private tick(seconds: number): void {
    const { building } = this.store
    if (!building) return
    const { now } = this.stage
    const readings: Readings = {
      number: (point) => this.store.smoothed(point, now),
      isOn: (point) => {
        const values = building.points.get(point)
        return (values?.true_value ?? values?.measured) === true
      },
      flow: (way) => litresIn(building.flows, [way]),
    }
    this.installation.update(readings, this.isMoving ? seconds : 0)
    const text = this.installation.describe()
    if (this.description.textContent !== text) this.description.textContent = text
  }
}

/** While the time of the building stands still, so does everything in it. */
function standsStill({ mode, programs, held_by: heldBy }: Building): boolean {
  if (mode.type === 'paused' || mode.type === 'step') return true
  return programs.some((program) => holdsTime(program, heldBy))
}

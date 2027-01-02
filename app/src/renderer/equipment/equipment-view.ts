import { Pace, setText } from '../ui/dom'
import { Box3, type Object3D, Vector3 } from 'three/webgpu'
import { AROUND_CABLES, setFaint } from '../scene/fade'
import type { Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import type { Target } from '../scene/pick'
import type { Stage } from '../scene/stage'
import { lampsAt } from '../building/light'
import type { Building } from '../state/building'
import type { Store } from '../state/store'
import { holdsTime } from '../ui/programs'
import { equipmentIn, type SystemId } from '../ui/systems'
import { coolingOf } from './cooling'
import { Installation } from './installation'
import type { EquipmentModel, Readings } from './model'
import { litresIn, tapWaterOf } from './tap-water'
import { type TourStep, typeOf } from './type'

/** From where a piece of equipment is looked at: to the right, up and to its front. */
const VIEW = [-0.22, 0.27, 1] as const
/** The same for what hangs from the ceiling, which would hide it from above. The camera goes no lower. */
const VIEW_FROM_BELOW = [-0.15, -0.045, 1] as const
/** Closer than this to a wall on its left, it is seen from the right, in metres. */
const NEAR_WALL = 1.6
const UP = new Vector3(0, 1, 0)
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
  private readonly pace = new Pace()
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
    const joined = installation.join()
    stage.add(installation.object)
    for (const { one, parts } of joined) stage.fades.join(one, parts)
    const rooms = new Map(model.equipment.map(({ id, room }) => [id, room]))
    this.targets = installation.all.map(({ id, name, bounds }) => ({
      kind: 'equipment',
      id,
      name,
      box: bounds,
      room: rooms.get(id),
    }))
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

  /**
   * Flies to a piece of equipment, and looks at its front. What hangs from the ceiling is seen from the
   * open side of the building, which is turned by so many degrees.
   */
  lookAt(id: string, openSide: number): void {
    const model = this.installation.get(id)
    if (!model) return
    const { object, bounds, sensors } = model
    const { building } = this.store
    const hangs = building && typeOf(building.model, id)?.look.below_ceiling_m !== undefined
    object.updateWorldMatrix(true, false)
    const [x, y, z] = VIEW
    const aside = this.hasWallOnLeft(model) ? -x : x
    const direction: Point = (
      hangs
        ? new Vector3(...VIEW_FROM_BELOW).applyAxisAngle(UP, (openSide * Math.PI) / 180)
        : new Vector3(aside, y, z).transformDirection(object.matrixWorld)
    ).toArray()
    const beside = sensors.length > 0 ? BESIDE : 0
    this.stage.rig.flyTo(bounds, direction, { beside, closest: CLOSEST })
  }

  /** Flies to some of its parts, for a stop of its tour. All of it is in the picture when none is drawn. */
  lookAtParts(id: string, { parts, from, around_m: around = 0 }: Omit<TourStep, 'text'>): void {
    const model = this.installation.get(id)
    if (!model) return
    const space = new Box3()
    for (const part of parts) space.union(model.parts.get(part) ?? new Box3())
    if (space.isEmpty()) space.copy(model.bounds)
    const { right, up, front } = from
    const aside = right < 0 && this.hasWallOnLeft(model) ? -right : right
    const direction = new Vector3(aside, up, front).transformDirection(model.object.matrixWorld)
    this.stage.rig.flyTo(space.expandByScalar(around), direction.toArray())
  }

  /** Whether a wall is so close on its left that the camera would be behind it. */
  private hasWallOnLeft({ id, object, bounds }: EquipmentModel): boolean {
    const { model } = this.store.building ?? {}
    const room = model?.rooms.find((it) => {
      return it.id === model.equipment.find((equipment) => equipment.id === id)?.room
    })
    if (!room) return false
    const { position: at, size } = room
    const space = new Box3(
      new Vector3(at.x_m, at.z_m, -at.y_m - size.depth_m),
      new Vector3(at.x_m + size.width_m, at.z_m + size.height_m, -at.y_m),
    )
    const middle = bounds.getCenter(new Vector3())
    const right = new Vector3(1, 0, 0).transformDirection(object.matrixWorld)
    // How far it is along the axis of the equipment to where the room ends
    const free = (side: 1 | -1) => {
      const end = right.clone().multiplyScalar(side)
      return Math.abs(end.x) > Math.abs(end.z)
        ? Math.abs((end.x > 0 ? space.max.x : space.min.x) - middle.x)
        : Math.abs((end.z > 0 ? space.max.z : space.min.z) - middle.z)
    }
    return free(-1) < NEAR_WALL && free(1) > free(-1)
  }

  private fade(): void {
    const { installation, selected, system } = this
    const { fades } = this.stage
    const model = selected === null ? undefined : installation.get(selected)
    for (const { id, inside } of installation.all) if (inside) inside.visible = id === selected
    setFaint(installation.object, system === 'el' ? AROUND_CABLES : 0)
    // Equipment has many parts inside each other.
    if (system !== 'el') {
      for (const { object } of installation.all) setFaint(object, EQUIPMENT_FAINT)
    }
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
    if (!building || !['air', 'heat', 'cool', 'el', 'water'].includes(system))
      return [installation.object]
    const belongs = new Set(equipmentIn(building, system))
    const equipment = installation.all.filter(({ id }) => belongs.has(id))
    // Glass ducts show the air in them. The pipes are cut open for that, and the pulses of a cable
    // are around it.
    const { connections: ofTaps } = tapWaterOf(building.model)
    const cooling = coolingOf(building.model)
    const lines = building.model.connections.filter(({ id, medium }) => {
      if (system === 'el') return medium === 'electricity'
      const isCooling = cooling.connections.has(id) && medium !== 'air'
      if (system === 'cool' || isCooling) return system === 'cool' && isCooling
      return medium === 'water' && system !== 'air' && ofTaps.has(id) === (system === 'water')
    })
    const drawn = installation.connections?.object.children ?? []
    return [
      ...equipment.map(({ object }) => object),
      ...drawn.filter(({ name }) => lines.some(({ id }) => id === name)),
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
        // A setpoint only has what is asked for.
        return (values?.true_value ?? values?.measured ?? values?.commanded) === true
      },
      hasPower: (equipment) => !building.withoutPower.has(equipment),
      electricity: (id) => building.electricity.get(id),
      hasTripped: (point) => building.tripped.has(point),
      light: (equipment) => lampsAt(building, equipment),
      flow: (way) => litresIn(building.flows, [way]),
      frost: (part) => building.frost?.[part],
      case: (part) => building.cases?.[part],
    }
    this.installation.update(readings, this.isMoving ? seconds : 0)
    const { rig, isFilmQuality } = this.stage
    for (const { bounds, seenFrom } of this.installation.all) {
      seenFrom?.(isFilmQuality ? 0 : bounds.distanceToPoint(rig.camera.position))
    }
    if (this.pace.isDue(seconds)) setText(this.description, this.installation.describe())
  }
}

/** While the time of the building stands still, so does everything in it. */
export function standsStill({ mode, programs, held_by: heldBy }: Building): boolean {
  if (mode.type === 'paused' || mode.type === 'step') return true
  return programs.some((program) => holdsTime(program, heldBy))
}

import type { Connection } from '../../shared/api'
import { Pace, setText } from '../ui/dom'
import { Box3, type Object3D, Ray, Vector3 } from 'three/webgpu'
import { AROUND_CABLES, setFaint } from '../scene/fade'
import type { Flight } from '../scene/camera'
import type { Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import type { Target } from '../scene/pick'
import type { Stage } from '../scene/stage'
import { lampsAt } from '../building/light'
import type { Building } from '../state/building'
import type { Store } from '../state/store'
import { holdsTime } from '../ui/programs'
import { equipmentIn, type SystemId } from '../ui/systems'
import { liquidLevels } from '../flows/refrigerant'
import { carriedBy } from './connections'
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

/** How far below the ceiling the view comes in, in metres, and how much lower the camera goes for that. */
const UNDER_CEILING = 0.15
const LOWER = [1, 0.8, 0.6, 0.4, 0.2]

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
    const [direction, options] = this.flightTo(model, openSide)
    this.stage.rig.flyTo(model.bounds, direction, options)
    this.clearTheWay(model, direction, options)
  }

  private flightTo(model: EquipmentModel, openSide: number): [Point, Flight] {
    const { id, object, sensors } = model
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
    const options = { beside: sensors.length > 0 ? BESIDE : 0, closest: CLOSEST }
    return [hangs ? direction : this.underCeiling(model, direction, options), options]
  }

  /**
   * A large machine is seen from so far away that the camera is outside its room. It then looks in below
   * the ceiling: from higher up, the edge of the roof would hide the top of the machine.
   */
  private underCeiling({ id, bounds }: EquipmentModel, from: Point, options: Flight): Point {
    const { model } = this.store.building ?? {}
    const roomId = model?.equipment.find((it) => it.id === id)?.room
    const room = model?.rooms.find((it) => it.id === roomId)
    if (!room) return from
    const { position: at, size } = room
    const ceiling = at.z_m + size.height_m
    const inside = new Box3(
      new Vector3(at.x_m, -Infinity, -at.y_m - size.depth_m),
      new Vector3(at.x_m + size.width_m, Infinity, -at.y_m),
    )
    const top = bounds.getCenter(new Vector3()).setY(bounds.max.y)
    const isHidden = (direction: Point) => {
      const camera = new Vector3(...this.stage.rig.viewOf(bounds, direction, options).position)
      if (inside.containsPoint(camera)) return false
      // Where the line to the top of the machine comes into the room
      const into = new Ray(camera, top.clone().sub(camera).normalize())
      const wall = into.intersectBox(inside, new Vector3())
      return wall !== null && wall.y > ceiling - UNDER_CEILING
    }
    const [x, y, z] = from
    const lower = LOWER.map((share): Point => [x, y * share, z])
    return lower.find((direction) => !isHidden(direction)) ?? lower.at(-1) ?? from
  }

  /**
   * Takes away what stands between the camera and the equipment that it looks at. Even as glass, a
   * large machine right in front of the camera would hide what is behind it.
   */
  private clearTheWay({ id, bounds }: EquipmentModel, direction: Point, options: Flight): void {
    const { installation, stage } = this
    const { position } = stage.rig.viewOf(bounds, direction, options)
    const between = bounds.clone().expandByPoint(new Vector3(...position))
    const kept = new Set(installation.connectedTo(id))
    const isInTheWay = (box: Box3) => box.intersectsBox(between) && !box.intersectsBox(bounds)
    for (const { object, bounds: box } of installation.all) {
      if (!kept.has(object) && isInTheWay(box)) stage.fades.fade(object, 'gone')
    }
    const { object: lines, ways } = installation.connections ?? {}
    for (const line of lines?.children ?? []) {
      if (kept.has(line)) continue
      const isNear = carriedBy(line).some((it) => {
        const { route = [], radius = 0 } = ways?.get(it) ?? {}
        return route.slice(1).some((to, i) => {
          const piece = new Box3().setFromPoints(
            [route[i] ?? to, to].map((at) => new Vector3(...at)),
          )
          return isInTheWay(piece.expandByScalar(radius))
        })
      })
      if (isNear) stage.fades.fade(line, 'gone')
    }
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
    const isShown = ({ id, medium }: Connection): boolean => {
      if (system === 'el') return medium === 'electricity'
      const isCooling = cooling.connections.has(id) && medium !== 'air'
      if (system === 'cool' || isCooling) return system === 'cool' && isCooling
      return medium === 'water' && system !== 'air' && ofTaps.has(id) === (system === 'water')
    }
    const lines = new Set(building.model.connections.filter(isShown).map(({ id }) => id))
    const drawn = installation.connections?.object.children ?? []
    return [
      ...equipment.map(({ object }) => object),
      ...drawn.filter((it) => carriedBy(it).some((id) => lines.has(id))),
    ]
  }

  private tick(seconds: number): void {
    const { building } = this.store
    if (!building) return
    const { now } = this.stage
    const levels = liquidLevels(building)
    const readings: Readings = {
      number: (point) => this.store.smoothed(point, now),
      status: (point) => {
        const status = building.points.get(point)?.measured
        return typeof status === 'number' ? status : undefined
      },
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
      level: (part) => levels.get(part),
    }
    this.installation.update(readings, this.isMoving ? seconds : 0)
    const { rig, isFilmQuality } = this.stage
    for (const model of this.installation.all) {
      model.seenFrom?.(isFilmQuality ? 0 : model.bounds.distanceToPoint(rig.camera.position))
    }
    this.installation.gather()
    if (this.pace.isDue(seconds)) setText(this.description, this.installation.describe())
  }
}

/** While the time of the building stands still, so does everything in it. */
export function standsStill({ mode, programs, held_by: heldBy }: Building): boolean {
  if (mode.type === 'paused' || mode.type === 'step') return true
  return programs.some((program) => holdsTime(program, heldBy))
}

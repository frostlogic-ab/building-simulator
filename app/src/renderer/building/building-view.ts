import { Box3, Group, type Object3D, Vector3 } from 'three/webgpu'
import type { Flight } from '../scene/camera'
import { type Look, setDim, setFaint } from '../scene/fade'
import type { Point } from '../scene/geometry'
import { type Materials, setLight, snowCover } from '../scene/materials'
import type { Target } from '../scene/pick'
import { Snowfall } from '../scene/snowfall'
import type { Stage } from '../scene/stage'
import { sunOverStockholm } from '../scene/sun'
import type { Building } from '../state/building'
import type { SystemId } from '../ui/systems'
import type { Selection } from '../ui/view'
import { isInUse, outdoorTemperature, snowInAir, snowOnGround } from './conditions'
import { createOffice, type Office } from './office'
import {
  type Block,
  blockOnStage,
  type Plan,
  PLANT_WALL,
  planOf,
  toStage,
  VIEW_SIDES,
} from './plan'
import { createShell, type Shell } from './shell'
import { createSurroundings } from './surroundings'

/** How the walls look: those on the open side, and all others with the roof. */
export interface Walls {
  front: Look
  shell: Look
}

/** Everything that is drawn of one building. */
export interface BuildingModel {
  /** In the real directions: x to the east, y up and z to the south. */
  object: Group
  /** What was built from the plan, turned the way the building stands. It is in `object`. */
  turned: Group
  shell: Shell
  offices: Office[]
  /** The ground and the trees. */
  surroundings: Group
}

/** From where the building is seen first: a little from the left and from above. */
const HOME: Point = [-0.3, 0.11, 1]

/** How much darker everything around the building is while one of its systems is looked at. */
const DIMMED = 0.8

/** The furniture has many edges, which would hide the air that passes it. */
const FURNITURE_FAINT = 0.75

/** From where a room is seen, through its open side. */
const INTO_ROOM: Point = [-0.12, 0.24, 1]

/** What is left of the light in the room when the lamps are off. From the 3D design. */
const LAMPS_OFF = 0.07

const clamp01 = (value: number) => Math.min(1, Math.max(0, value))

/** A room, and where the tag with its name is: at its lower left corner in the picture. */
export interface RoomTarget extends Target {
  readonly corner: Vector3
}

const boxOf = ({ from, to }: Block): Box3 => new Box3(new Vector3(...from), new Vector3(...to))

const groupsOf = (parts: Shell | Office): Group[] => Object.values(parts) as Group[]

/** Where the building stands, with a plant space beside it. */
function siteOf({ outline, plant }: Plan): Block {
  const site = boxOf(outline)
  if (plant) site.union(boxOf(plant).expandByVector(new Vector3(PLANT_WALL, 0, PLANT_WALL)))
  return { from: site.min.toArray(), to: site.max.toArray() }
}

/** Builds the whole picture of a building from its plan. */
export function createBuildingModel(plan: Plan, materials: Materials): BuildingModel {
  const shell = createShell(plan, materials)
  const offices = plan.rooms.map((room) => createOffice(room, materials))
  const floor = Math.min(...plan.rooms.map(({ inside }) => inside.from[1]))
  const turned = new Group()
  turned.rotation.y = (plan.turns * Math.PI) / 2
  const surroundings = createSurroundings(siteOf(plan), floor, materials)
  turned.add(...groupsOf(shell), surroundings)
  for (const office of offices) turned.add(...groupsOf(office))
  return { object: new Group().add(turned), turned, shell, offices, surroundings }
}

/** Keeps the building on the stage as it is in the newest state of the core. */
export class BuildingView {
  /** The rooms that can be chosen in the picture. */
  rooms: readonly RoomTarget[] = []
  private shown: { key: string; model: BuildingModel; snowfall: Snowfall } | null = null
  private walls: Walls = { front: 'glass', shell: 'solid' }
  private open: Selection['kind'] | null = null
  private isCleared = false
  private system: SystemId = 'all'
  private dim = 0
  private whole = new Box3()
  private turns = 0
  private inUse = false
  /** How strongly the lamps shine. It follows `inUse` within a moment. */
  private lamps = 0
  private snow = 1
  private outdoors = 0
  private daylight = 1

  constructor(
    private readonly stage: Stage,
    private readonly materials: Materials,
  ) {
    stage.onFrame((seconds) => {
      this.tick(seconds)
    })
  }

  /** Takes in the newest state. The building is only built again when its shape has changed. */
  update(building: Building): void {
    const { time } = building
    this.stage.setTime(time)
    this.daylight = clamp01((sunOverStockholm(time).altitude + 8) / 14)
    this.outdoors = outdoorTemperature(building) ?? this.outdoors

    const plan = planOf(building.model)
    const key = JSON.stringify(plan)
    const isNew = key !== this.shown?.key
    if (isNew) this.build(plan, key)
    const inUse = isInUse(time)
    if (isNew || inUse !== this.inUse) this.setInUse(inUse, isNew)
  }

  setWalls(walls: Walls): void {
    this.walls = walls
    this.fade(this.stage.fades.fade.bind(this.stage.fades))
  }

  /**
   * Turns to glass what is in front of a room, or everything around equipment that stands in none.
   * With `null`, the walls are as the user wants them.
   */
  setOpen(open: Selection['kind'] | null): void {
    this.open = open
    this.fade(this.stage.fades.fade.bind(this.stage.fades))
  }

  /** Turns what stands in the rooms to glass, so that it hides no equipment there. */
  setCleared(isCleared: boolean): void {
    if (isCleared === this.isCleared) return
    this.isCleared = isCleared
    this.fade(this.stage.fades.fade.bind(this.stage.fades))
  }

  /** Which way equipment looks to face the user, in degrees as in the building file. */
  get front(): number {
    return this.turns * 90
  }

  /** Lets what does not belong to the system fade like glass, and dims what is outside. */
  setSystem(system: SystemId): void {
    if (system === this.system) return
    this.system = system
    this.fade(this.stage.fades.fade.bind(this.stage.fades))
  }

  /** Flies to where the whole building is in the picture. */
  lookAtAll(flight?: Flight): void {
    this.stage.rig.flyTo(this.whole, toStage(HOME, this.turns), flight)
  }

  /** Flies to a room, and looks into it. */
  lookInto(id: string): void {
    const room = this.rooms.find((it) => it.id === id)
    if (room) this.stage.rig.flyTo(room.box, toStage(INTO_ROOM, this.turns))
  }

  private build(plan: Plan, key: string): void {
    const { stage } = this
    const isFirst = this.shown === null
    this.shown?.snowfall.dispose()
    const model = createBuildingModel(plan, this.materials)
    const bounds = boxOf(plan.outline)
    const dry = plan.rooms.map(({ inside }) => boxOf(inside).expandByScalar(0.4))
    if (plan.plant) {
      const plant = boxOf(plan.plant).expandByScalar(0.4)
      dry.push(plant)
      bounds.union(plant)
    }
    const middle = bounds.getCenter(new Vector3()).setY(plan.outline.from[1])
    // Nothing falls below the ground in front of where it is cut.
    const below = new Vector3(1000, 1000, 1000)
    dry.push(
      new Box3(middle.clone().sub(below), middle.clone().add(below).setY(plan.outline.from[1])),
    )
    const motion = matchMedia('(prefers-reduced-motion: reduce)')
    const snowfall = new Snowfall(middle, dry, () => motion.matches)
    model.turned.add(snowfall.object)

    this.shown = { key, model, snowfall }
    this.snow = snowOnGround(this.outdoors)
    this.setSnow()
    const onStage = (block: Block) => boxOf(blockOnStage(block, plan.turns))
    const seen = onStage({ from: bounds.min.toArray(), to: bounds.max.toArray() })
    // The light inside is that of one room, so the largest one gets it.
    const size = ({ inside: { from, to } }: Plan['rooms'][number]) =>
      (to[0] - from[0]) * (to[2] - from[2])
    const main = plan.rooms.toSorted((a, b) => size(b) - size(a))[0]
    stage.show({
      object: model.object,
      bounds: seen,
      ...(plan.plant && { workspace: onStage(plan.plant) }),
      front: toStage([0, 0, 1], plan.turns),
      ...(main && { room: { inside: onStage(main.inside), windows: windowsOf(main, plan.turns) } }),
    })
    this.fade(stage.fades.set.bind(stage.fades))
    this.setDim(this.dim)
    this.turns = plan.turns
    this.whole = seen.clone().expandByScalar(0.5)
    this.rooms = plan.rooms.map(({ id, name, inside, walls }) => {
      const corner: Point = [
        inside.from[0] + 0.15,
        inside.from[1] + 0.1,
        inside.to[2] + (walls.front?.thickness ?? 0),
      ]
      return {
        kind: 'room',
        id,
        name,
        box: onStage(inside),
        corner: new Vector3(...toStage(corner, plan.turns)),
      }
    })
    if (isFirst) this.lookAtAll({ seconds: 0 })
  }

  private fade(how: (group: Object3D, look: Look) => void): void {
    if (!this.shown) return
    const { open, system, walls, isThrough } = this
    const { shell, offices } = this.shown.model
    const { front, plant, plantLamps, ...rooms } = shell
    // For the temperature of the rooms, the rooms themselves stay.
    const isOne = isThrough || system === 'temp'
    how(front, isOne || open ? 'glass' : walls.front)
    for (const group of [plant, plantLamps]) how(group, isOne ? 'glass' : walls.shell)
    for (const group of Object.values<Group>(rooms)) {
      how(group, isThrough ? 'glass' : isOne ? 'solid' : walls.shell)
    }
    for (const group of offices.flatMap(groupsOf)) {
      how(group, isThrough || this.isCleared ? 'glass' : 'solid')
      setFaint(group, FURNITURE_FAINT)
    }
  }

  private setInUse(inUse: boolean, atOnce: boolean): void {
    this.inUse = inUse
    for (const { people } of this.shown?.model.offices ?? []) people.visible = inUse
    if (atOnce) this.setLamps(inUse ? 1 : 0)
    this.stage.refreshLight()
  }

  private setLamps(level: number): void {
    this.lamps = level
    for (const { lights } of this.shown?.model.offices ?? []) setLight(lights, level)
    this.stage.setLamps(LAMPS_OFF + (1 - LAMPS_OFF) * level)
  }

  /** Whether equipment, or a system that goes through the whole building, is looked at. */
  private get isThrough(): boolean {
    return this.open === 'equipment' || this.system === 'air' || this.system === 'heat'
  }

  private setDim(amount: number): void {
    this.dim = amount
    this.stage.setSkyDim(amount)
    if (this.shown) setDim(this.shown.model.surroundings, amount)
  }

  private setSnow(): void {
    if (!this.shown) return
    snowCover.value = this.snow
    const { shell } = this.shown.model
    shell.roofSnow.visible = this.snow > 0.5
  }

  private tick(seconds: number): void {
    if (!this.shown) return
    const lamps = this.inUse ? 1 : 0
    if (this.lamps !== lamps) {
      const next = this.lamps + (lamps - this.lamps) * (1 - Math.exp(-seconds * 9))
      const isThere = Math.abs(lamps - next) < 0.01
      this.setLamps(isThere ? lamps : next)
      if (isThere) this.stage.refreshLight()
    }
    const snow = snowOnGround(this.outdoors)
    if (this.snow !== snow) {
      const next = this.snow + (snow - this.snow) * (1 - Math.exp(-seconds * 5))
      this.snow = Math.abs(snow - next) < 0.01 ? snow : next
      this.setSnow()
      if (this.snow === snow) this.stage.refreshLight()
    }
    const dim = this.isThrough || this.system === 'temp' ? DIMMED : 0
    if (this.dim !== dim) {
      const next = this.dim + (dim - this.dim) * (1 - Math.exp(-seconds * 6))
      this.setDim(Math.abs(dim - next) < 0.005 ? dim : next)
    }
    const daylight = this.daylight * (1 - this.dim)
    this.shown.snowfall.update(seconds, snowInAir(this.outdoors), daylight)
  }
}

/** How the window area of a room is shared between the south, east, north and west side. */
function windowsOf(
  { walls }: Plan['rooms'][number],
  turns: number,
): [number, number, number, number] {
  const shares: [number, number, number, number] = [0, 0, 0, 0]
  VIEW_SIDES.forEach((side, i) => {
    const area = (walls[side]?.openings ?? []).reduce(
      (sum, { from, to, sill, head }) => sum + (to - from) * (head - sill),
      0,
    )
    shares[(i + turns) % 4] = area
  })
  const total = shares.reduce((sum, area) => sum + area, 0)
  return total === 0 ? shares : (shares.map((area) => area / total) as typeof shares)
}

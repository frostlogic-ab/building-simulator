import { Box3, Group, Vector3 } from 'three/webgpu'
import type { Flight, View } from '../scene/camera'
import type { Room as LitRoom } from '../scene/daylight'
import { AROUND_CABLES, keepUncut, type Look, setDim, setFaint } from '../scene/fade'
import type { Point } from '../scene/geometry'
import {
  cityAwake,
  hazeFrom,
  type Materials,
  season,
  setLight,
  snowCover,
} from '../scene/materials'
import { keepStill, mergePaint } from '../scene/paint'
import type { Target } from '../scene/pick'
import { Precipitation } from '../scene/precipitation'
import { daytime, lampsOutsideAt } from '../scene/sky'
import { forgetWords } from '../scene/words'
import type { Stage } from '../scene/stage'
import { standsStill } from '../equipment/equipment-view'
import type { Building } from '../state/building'
import type { SystemId } from '../ui/systems'
import type { Selection } from '../ui/view'
import { cityAwakeAt, peopleIn, seasonOf, weatherLook, type WeatherLook } from './conditions'
import { lightIn, type RoomLight } from './light'
import { type Furnished, furnish, inTheWay } from './furnish'
import { mergedOf } from './hall'
import {
  type Block,
  blockOnStage,
  footprintsOf,
  fromStage,
  GROUND,
  levelAt,
  type Plan,
  planOf,
  type RoomPlan,
  type SpacePlan,
  toStage,
  VIEW_SIDES,
} from './plan'
import { createShell, type Shell, type Storey } from './shell'
import { FURNITURE_SETS } from './rooms'
import { canSee, obstaclesIn } from './sight'
import { createSurroundings, type Surroundings } from './surroundings'

/** A storey with what is in its rooms. One that the building file does not describe is empty. */
export interface FurnishedStorey extends Storey {
  furnished: Furnished | null
}

/** Everything that is drawn of one building. */
export interface BuildingModel {
  /** In the real directions: x to the east, y up and z to the south. */
  object: Group
  /** What was built from the plan, turned the way the building stands. It is in `object`. */
  turned: Group
  /** From the lowest one to the highest one. */
  storeys: FurnishedStorey[]
  plant: Omit<Shell, 'storeys'>
  /** The ground, the trees and the city. */
  surroundings: Surroundings
}

/** From where the building is seen first: a little from the left and from above. */
const HOME: Point = [-0.3, 0.11, 1]
/** The same for a building with more floors, whose roof does not hide them. */
const HOME_WITH_FLOORS: Point = [-0.3, 0.27, 1]
/** The same for one whose roof is partly taken away: from so high that one looks down between the beams. */
const HOME_OVER_BEAMS: Point = [-0.34, 0.5, 1]
/** From where it is seen when a floor is cut open: high above, to look into it. */
const INTO_FLOOR: Point = [-0.25, 0.74, 1]

/** How fast the cut moves: this share of the way is left after a second. */
const CUT_SPEED = 6

/** How much darker everything around the building is while one of its systems is looked at. */
const DIMMED = 0.8
/** The same for the electricity, whose pulses are small. */
const DIMMED_AROUND_CABLES = 0.92

/** The furniture has many edges, which would hide the air that passes it. */
const FURNITURE_FAINT = 0.75

/**
 * The camera is so near to a floor, in metres, that cups and fingers can be seen, or so far away
 * again that they cannot. The two differ, so that nothing comes and goes between them.
 */
const [NEAR, FAR] = [17, 20]

/** From where a room is seen, through its open side. */
const INTO_ROOM: Point = [-0.12, 0.24, 1]
/** The same for a part of a hall: from so low that one looks in under its beams. */
const UNDER_BEAMS: Point = [-0.12, 0.12, 1]

/** What is left of the light in the room when the lamps are off. From the 3D design. */
const LAMPS_OFF = 0.07

/**
 * A room, and where the tag with its name is: at its lower left corner in the picture. Where a wall is
 * in front of that, it is at the upper left one.
 */
export interface RoomTarget extends Target {
  readonly corner: Vector3
  /** The lower right corner. */
  readonly end: Vector3
  /** Its floor, where 0 is the lowest one. */
  readonly level: number
  /** Whether another room hides it from the front. */
  readonly isBehind: boolean
  /** Whether it is a part of a larger room, with no wall on at least one side. */
  readonly isInHall: boolean
}

/** Where the tag of a room can be, as shares of the way from its left to its right corner. */
const TAG_PLACES = [0, 0.2, 0.4, 0.6] as const

const boxOf = ({ from, to }: Block): Box3 => new Box3(new Vector3(...from), new Vector3(...to))

const insideStorey = ({ furnished }: FurnishedStorey): Group[] =>
  furnished
    ? [
        furnished.furniture,
        furnished.details,
        furnished.goods.object,
        furnished.lights,
        furnished.crowd.object,
      ]
    : []

const groupsOf = (storey: FurnishedStorey): Group[] => {
  const { front, shell, lid, frontLid, roofSnow, frontSnow } = storey
  return [front, shell, lid, frontLid, roofSnow, frontSnow, ...insideStorey(storey)]
}

/**
 * Builds the whole picture of a building from its plan. Furniture keeps clear of `equipment`, which
 * is what stands in the rooms.
 */
export function createBuildingModel(
  plan: Plan,
  materials: Materials,
  equipment: readonly Block[] = [],
): BuildingModel {
  forgetWords()
  const { storeys: empty, ...plant } = createShell(plan, materials)
  const storeys = empty.map((storey): FurnishedStorey => {
    const { rooms } = storey
    return {
      ...storey,
      furnished:
        rooms.length > 0 ? furnish(rooms, plan.stairs, equipment, materials, plan.exterior) : null,
    }
  })
  const turned = new Group()
  turned.rotation.y = (plan.turns * Math.PI) / 2
  const surroundings = createSurroundings(plan, materials)
  mergePaint(surroundings.object, materials)
  keepUncut(surroundings.object)
  turned.add(...storeys.flatMap(groupsOf), ...Object.values<Group>(plant), surroundings.object)
  return { object: new Group().add(turned), turned, storeys, plant, surroundings }
}

/**
 * What must be built again when it changes. A door stays where it is when equipment is put on its
 * wall: only a building that is drawn anew, for another reason, looks for a better place for it.
 */
const shapeOf = (plan: Plan): string =>
  JSON.stringify(plan, (name, value: unknown) =>
    name === 'door' || name === 'doors' ? undefined : value,
  )

/** Keeps the building on the stage as it is in the newest state of the core. */
export class BuildingView {
  /** The rooms that can be chosen in the picture. */
  rooms: readonly RoomTarget[] = []
  private shown: { key: string; model: BuildingModel; falling: Precipitation } | null = null
  /** The names of the floors, from the lowest one to the highest one. */
  floors: readonly string[] = []
  private plan: Plan | null = null
  /** The highest floor in the picture. `null` is all of the building with its roof. */
  private topFloor: number | null = null
  private isFrontClosed = false
  /** Where it is cut now, on its way to where it is to be. `null` when it is whole. */
  private cut: number | null = null
  private open: Selection['kind'] | null = null
  private isCleared = false
  private system: SystemId = 'all'
  private dim = 0
  private whole = new Box3()
  /** What can hide a room. */
  private obstacles: ReturnType<typeof obstaclesIn> = []
  private turns = 0
  private model: Building['model'] | null = null
  /** Where equipment stands on the floors, as people know it. */
  private equipmentAt = ''
  private isStill = true
  /** Whether each storey shows all its details, from the lowest one. */
  private detailed: boolean[] = []
  /** How strongly the lamps and the screens of each room are to shine, by its id. */
  private wantedLight: ReadonlyMap<string, RoomLight> = new Map()
  /** How strongly they shine now. They follow within a moment. */
  private light: ReadonlyMap<string, RoomLight> = new Map()
  private snow = 1
  private weather: WeatherLook | null = null
  /** How strongly the lamps outside shine, from 0 to 1. */
  private lampsOutside = -1

  constructor(
    private readonly stage: Stage,
    private readonly materials: Materials,
  ) {
    stage.onFrame((seconds) => {
      this.tick(seconds)
    })
    stage.onCut(() => {
      this.shown?.falling.restart()
      const moved = this.furnished.map(({ crowd }) => crowd.restart())
      if (moved.includes(true)) this.stage.refreshShadow()
    })
  }

  /** Takes in the newest state. The building is only built again when its shape has changed. */
  update(building: Building): void {
    const weather = weatherLook(building)
    this.weather = weather
    this.stage.setSky(weather.time, weather.clouds)
    const { green, leaves, autumn } = seasonOf(weather.time)
    season.green.value = green
    season.leaves.value = leaves
    season.autumn.value = autumn
    cityAwake.value = cityAwakeAt(weather.time)

    const plan = planOf(building.model)
    const key = shapeOf(plan)
    const isNew = key !== this.shown?.key
    if (isNew || building.model !== this.model) {
      const equipment = footprintsOf(building.model, plan.turns)
      if (isNew) {
        this.build(plan, key, equipment)
        this.equipmentAt = JSON.stringify(equipment)
      } else this.moveEquipment(equipment)
      this.model = building.model
    }
    this.isStill = standsStill(building)
    this.wantedLight = new Map(
      building.model.rooms.map((room) => [room.id, lightIn(building, room)]),
    )
    if (isNew) this.setLight(this.wantedLight)
    this.showPeople(building)
  }

  /** Closes the open side of the building with its real walls, or opens it. */
  setFrontClosed(isClosed: boolean): void {
    if (isClosed === this.isFrontClosed) return
    this.isFrontClosed = isClosed
    this.fade()
  }

  /** Cuts the building open above a floor. With `null` it gets its roof back. */
  setTopFloor(floor: number | null): void {
    if (floor === this.topFloor) return
    // From the top of the building, or the cut would first come down through the air.
    this.cut ??= this.whole.max.y
    this.topFloor = floor
    this.fade()
    // What comes back into the picture must be there before the cut has passed it.
    this.hideAbove(Math.max(this.cut, this.wantedCut() ?? Infinity))
  }

  /** On which floor something at this height is. What stands on the roof is one above the last. */
  levelAt(height: number): number {
    return this.plan ? levelAt(this.plan.floors, height) : 0
  }

  /** Whether something on this floor is in the picture. */
  isShown(level: number): boolean {
    return this.topFloor === null || level <= this.topFloor
  }

  /**
   * Where the tag of a room is: at its left corner, or further to the right where no wall and no roof
   * is between that place and the camera. Gives nothing when there is no such place.
   */
  tagPlaceOf({ corner, end }: RoomTarget): Vector3 | null {
    // One looks through walls of glass.
    if (this.isThrough) return corner
    const eye = this.onPlan(this.stage.rig.camera.position).toArray()
    const shown = {
      cut: this.wantedCut(),
      isFrontClosed: this.isFrontClosed && this.open !== 'room',
    }
    const places = TAG_PLACES.map((share) => corner.clone().lerp(end, share))
    return (
      places.find((at) => canSee(eye, this.onPlan(at).toArray(), this.obstacles, shown)) ?? null
    )
  }

  /**
   * Turns to glass what is in front of a room, or everything around equipment that stands in none.
   * With `null`, the walls are as the user wants them.
   */
  setOpen(open: Selection['kind'] | null): void {
    this.open = open
    this.fade()
  }

  /** Turns what stands in the rooms to glass, so that it hides no equipment there. */
  setCleared(isCleared: boolean): void {
    if (isCleared === this.isCleared) return
    this.isCleared = isCleared
    this.fade()
  }

  /** Which way equipment looks to face the user, in degrees as in the building file. */
  get front(): number {
    return this.turns * 90
  }

  /** Lets what does not belong to the system fade like glass, and dims what is outside. */
  setSystem(system: SystemId): void {
    if (system === this.system) return
    this.system = system
    this.fade()
  }

  /** Flies to where the whole building is in the picture. */
  lookAtAll(flight?: Flight): void {
    const { plan, topFloor, whole } = this
    const floor = topFloor === null ? undefined : plan?.floors[topFloor]
    if (floor) {
      const box = whole.clone()
      box.max.y = floor.top
      this.stage.rig.flyTo(box, toStage(INTO_FLOOR, this.turns), flight)
      return
    }
    this.stage.rig.flyTo(whole, toStage(this.home, this.turns), flight)
  }

  private get home(): Point {
    if ((this.plan?.exterior.roof.beams?.open ?? 0) > 0) return HOME_OVER_BEAMS
    return this.floors.length > 1 ? HOME_WITH_FLOORS : HOME
  }

  /** Views of the whole building from its left to its right, for a camera that goes round it. */
  around(count: number): View[] {
    const up = Math.max(this.home[1], HOME_WITH_FLOORS[1])
    return Array.from({ length: count }, (_, index) => {
      const angle = (index / Math.max(count - 1, 1) - 0.5) * 1.7
      const from: Point = [Math.sin(angle), up, Math.cos(angle)]
      return this.stage.rig.viewOf(this.whole, toStage(from, this.turns))
    })
  }

  /** Flies to a room, and looks into it. */
  lookInto(id: string): void {
    const room = this.rooms.find((it) => it.id === id)
    if (!room) return
    // Only from above can one see into a room behind another one.
    const isCut = this.topFloor === room.level
    const from = room.isBehind && isCut ? INTO_FLOOR : room.isInHall ? UNDER_BEAMS : INTO_ROOM
    this.stage.rig.flyTo(room.box, toStage(from, this.turns))
  }

  private build(plan: Plan, key: string, equipment: readonly Block[]): void {
    const { stage } = this
    const isFirst = this.shown === null
    this.shown?.falling.dispose()
    const model = createBuildingModel(plan, this.materials, equipment)
    const { plantFront, plant: plantSpace } = model.plant
    const groups = [...model.storeys.flatMap(groupsOf), plantFront, plantSpace]
    for (const group of groups) mergePaint(group, this.materials)
    keepStill(model.object)
    const bounds = boxOf(plan.outline)
    const spaces = [...plan.rooms, ...plan.hollows]
    const dry = spaces.map(({ inside }) => boxOf(inside).expandByScalar(0.4))
    if (plan.plant) {
      const plant = boxOf(plan.plant).expandByScalar(0.4)
      dry.push(plant)
      bounds.union(plant)
    }
    const middle = bounds.getCenter(new Vector3()).setY(GROUND)
    // Nothing falls below the ground in front of where it is cut.
    const below = new Vector3(1000, 1000, 1000)
    dry.push(new Box3(middle.clone().sub(below), middle.clone().add(below).setY(GROUND)))
    const falling = new Precipitation(middle, dry, () => this.stage.lessMotion)
    model.turned.add(falling.object)

    this.shown = { key, model, falling }
    this.snow = this.weather?.snowOnGround ?? 0
    this.setSnow()
    this.lampsOutside = -1
    const { site, lamps } = model.surroundings
    hazeFrom.value = model.surroundings.hazeFrom
    const onStage = (block: Block) => boxOf(blockOnStage(block, plan.turns))
    const seen = onStage({ from: bounds.min.toArray(), to: bounds.max.toArray() })
    stage.show({
      object: model.object,
      // Trees and lamps throw their shadows too.
      bounds: seen.clone().union(onStage(site)),
      lampsOutside: lamps.map((lamp) => toStage(lamp, plan.turns)),
      ...(plan.plant && { workspace: onStage(plan.plant) }),
      front: toStage([0, 0, 1], plan.turns),
      rooms: litRoomsOf(plan),
    })
    this.plan = plan
    this.obstacles = obstaclesIn(plan)
    this.floors = plan.floors.map(({ name }) => name)
    this.fade()
    stage.fades.finish(model.object)
    this.cut = this.wantedCut()
    stage.fades.cutAbove(this.cut)
    this.hideAbove(this.cut ?? Infinity)
    this.setDim(this.dim)
    this.turns = plan.turns
    this.whole = seen.clone().expandByScalar(0.5)
    this.rooms = plan.rooms.map(({ id, name, inside, walls, level, isBehind, openSides }) => {
      const isHidden = isBehind && !openSides.includes('front')
      const corner: Point = [
        inside.from[0] + 0.15,
        // Right under the ceiling, which hides it until the floor is cut open.
        isHidden ? inside.to[1] + 0.04 : inside.from[1] + 0.1,
        inside.to[2] + (isHidden ? 0 : (walls.front?.thickness ?? 0)),
      ]
      const end: Point = [inside.to[0], corner[1], corner[2]]
      return {
        kind: 'room',
        id,
        name,
        box: onStage(inside),
        level,
        isBehind,
        isInHall: openSides.length > 0,
        corner: new Vector3(...toStage(corner, plan.turns)),
        end: new Vector3(...toStage(end, plan.turns)),
      }
    })
    if (isFirst) this.lookAtAll({ seconds: 0 })
  }

  private fade(): void {
    if (!this.shown) return
    const { open, system, isThrough } = this
    const { fades } = this.stage
    const { storeys, plant } = this.shown.model
    // For the temperature of the rooms, the rooms themselves stay.
    const isOne = isThrough || system === 'temp'
    const glass: Look = 'glass'
    const front: Look = !this.isFrontClosed || open === 'room' ? 'gone' : isOne ? glass : 'solid'
    const inside: Look = isThrough || this.isCleared ? glass : 'solid'
    for (const storey of storeys) {
      fades.fade(storey.front, front)
      fades.fade(storey.shell, isThrough ? glass : 'solid')
      // The roof of a hall is higher than the floor beside it, so it is no part of any cut.
      const isOpen = storey.isHall && this.topFloor !== null
      const lid: Look = isOpen ? 'gone' : isThrough ? glass : 'solid'
      for (const group of [storey.lid, storey.roofSnow]) fades.fade(group, lid)
      for (const group of [storey.frontLid, storey.frontSnow]) {
        fades.fade(group, isOpen ? 'gone' : front)
      }
      for (const group of insideStorey(storey)) {
        // So many packages of glass would only be a mist.
        const isGoods = group === storey.furnished?.goods.object
        fades.fade(group, isGoods && inside === glass ? 'gone' : inside)
        setFaint(group, FURNITURE_FAINT)
      }
    }
    fades.fade(plant.plantFront, front)
    fades.fade(plant.plantSnow, isThrough ? glass : 'solid')
    for (const group of [plant.plant, plant.plantLamps]) fades.fade(group, isOne ? glass : 'solid')
    // On the way back to solid it stays as it was, or it would flash.
    if (!isThrough) return
    const shells = storeys.flatMap(({ front, shell, lid, frontLid, roofSnow, frontSnow }) => [
      front,
      shell,
      lid,
      frontLid,
      roofSnow,
      frontSnow,
    ])
    const { plantFront, plantSnow, plantLamps } = plant
    for (const group of [...shells, plantFront, plantSnow, plant.plant, plantLamps]) {
      setFaint(group, system === 'el' ? AROUND_CABLES : 0)
    }
  }

  /** The height above which nothing is to be in the picture. */
  private wantedCut(): number | null {
    const floor = this.topFloor === null ? undefined : this.plan?.floors[this.topFloor]
    if (!floor) return null
    const storeys = this.shown?.model.storeys ?? []
    const isUpTo = ({ base, level }: Storey) =>
      base < floor.top && (level === null || level <= (this.topFloor ?? Infinity))
    return Math.max(...storeys.filter(isUpTo).map(({ cut }) => cut))
  }

  /** What lies above the cut costs no time. A ceiling right at the cut is in the way, too. */
  private hideAbove(height: number): void {
    if (!this.shown) return
    const { fades } = this.stage
    const { storeys, plant } = this.shown.model
    for (const storey of storeys) {
      const isAbove = storey.base > height
      for (const group of [storey.front, storey.shell, ...insideStorey(storey)]) {
        fades.setHidden(group, isAbove)
      }
      const isOpen = storey.floorCut >= height
      for (const group of [storey.lid, storey.frontLid, storey.roofSnow, storey.frontSnow]) {
        fades.setHidden(group, isOpen)
      }
    }
    // It can stand on the roof, or on the ground beside the building.
    const isPlantAbove = this.plantBase >= height
    for (const group of Object.values<Group>(plant)) fades.setHidden(group, isPlantAbove)
  }

  private moveCut(seconds: number): void {
    const wanted = this.wantedCut()
    if (this.cut === wanted) return
    const end = wanted ?? this.whole.max.y
    const share = this.stage.lessMotion ? 1 : 1 - Math.exp(-seconds * CUT_SPEED)
    const next = (this.cut ?? end) + (end - (this.cut ?? end)) * share
    const isThere = Math.abs(end - next) < 0.004
    this.cut = isThere ? wanted : next
    this.stage.fades.cutAbove(this.cut)
    if (isThere) this.hideAbove(wanted ?? Infinity)
  }

  /** The height on which the plant space and the masts stand. */
  private get plantBase(): number {
    const { plant, masts } = this.plan ?? { plant: null, masts: [] }
    return Math.min(plant?.from[1] ?? Infinity, ...masts.map(({ from }) => from[1]))
  }

  private get furnished(): Furnished[] {
    return (this.shown?.model.storeys ?? []).flatMap(({ furnished }) => furnished ?? [])
  }

  /** Says how many people are in the picture in each room, for example `Restaurant: 12 people.` */
  get peopleInWords(): string {
    const taken = this.furnished
      .flatMap(({ crowd }) => crowd.shown)
      .filter(({ people }) => people > 0)
      .map(
        ({ name, people }) => `${name}: ${people === 1 ? '1 person' : `${String(people)} people`}.`,
      )
    return taken.length > 0 ? taken.join(' ') : 'Nobody is in the building.'
  }

  private showPeople(building: Building): void {
    const people = new Map(building.model.rooms.map((it) => [it.id, peopleIn(building, it)]))
    const changed = this.furnished.map(({ crowd }) => crowd.show((room) => people.get(room) ?? 0))
    // Those who came or left take their shadows with them.
    if (changed.includes(true)) this.stage.refreshLight()
  }

  /** People walk around equipment that has another place now. The furniture stays. */
  private moveEquipment(equipment: readonly Block[]): void {
    const { plan } = this
    // The model is another one too when only a name or an address has changed.
    const places = JSON.stringify(equipment)
    if (!plan || places === this.equipmentAt) return
    this.equipmentAt = places
    for (const { rooms, furnished } of this.shown?.model.storeys ?? []) {
      if (furnished?.crowd.setEquipment(inTheWay(rooms, equipment))) this.stage.refreshShadow()
    }
  }

  /** Leaves out what is too small to see from where the camera is. A film has all of it. */
  private setDetails(isAll: boolean): void {
    const { rig, isFilmQuality } = this.stage
    const { position } = rig.camera
    this.shown?.model.storeys.forEach(({ base, cut, furnished }, i) => {
      if (!furnished) return
      const storey = this.whole.clone()
      storey.min.y = base
      storey.max.y = cut
      const away = storey.distanceToPoint(position)
      const isNear = isFilmQuality || away < (this.detailed[i] ? FAR : NEAR)
      furnished.details.visible = isAll || isNear
      furnished.crowd.setDetail(isAll ? 'all' : isNear ? 'near' : 'far')
      this.detailed[i] = isNear
      this.setGoods(furnished, isAll)
    })
  }

  /** Packages far away are only blocks. A hall is so long that this differs from one end to the other. */
  private setGoods({ goods }: Furnished, isAll: boolean): void {
    const { rig, isFilmQuality } = this.stage
    const at = this.onPlan(rig.camera.position)
    for (const { around, near, far } of goods.pieces) {
      const isNear =
        isFilmQuality || around.distanceToPoint(at) < (near.visible && !far.visible ? FAR : NEAR)
      near.visible = isAll || isNear
      far.visible = isAll || !isNear
    }
    // When no piece is near, the blocks of all of them are drawn in one go.
    const isFar = !goods.pieces.some(({ near }) => near.visible)
    goods.all.visible = isAll || isFar
    if (isFar) for (const { far } of goods.pieces) far.visible = false
  }

  /** A place on the stage, as the plan has it. */
  private onPlan({ x, y, z }: Vector3): Vector3 {
    return new Vector3(...fromStage([x, y, z], this.turns))
  }

  private setLight(light: ReadonlyMap<string, RoomLight>): void {
    this.light = light
    for (const { lightsIn } of this.furnished) {
      for (const [room, { lamps, screens }] of lightsIn) {
        setLight(lamps, light.get(room)?.lamps ?? 0)
        setLight(screens, light.get(room)?.screens ?? 0)
      }
    }
    // Rooms that are one hall have one light, which is that of most of its floor.
    const levels = lightGroupsOf(this.plan?.rooms ?? []).map((rooms) => {
      const areas = rooms.map(({ inside: { from, to } }) => (to[0] - from[0]) * (to[2] - from[2]))
      const all = areas.reduce((sum, area) => sum + area, 0)
      const lamps = rooms.reduce(
        (sum, { id }, i) => sum + (light.get(id)?.lamps ?? 0) * ((areas[i] ?? 0) / all),
        0,
      )
      return LAMPS_OFF + (1 - LAMPS_OFF) * lamps
    })
    this.stage.setLamps(levels)
  }

  /** Brings the lamps and the screens closer to what they are to be. */
  private moveLight(seconds: number): void {
    let [isMoving, isThere] = [false, true]
    const near = (now: number, wanted: number): number => {
      if (now === wanted) return now
      isMoving = true
      const next = now + (wanted - now) * (1 - Math.exp(-seconds * 9))
      if (Math.abs(wanted - next) < 0.01) return wanted
      isThere = false
      return next
    }
    const light = [...this.wantedLight].map(([room, wanted]): [string, RoomLight] => {
      const now = this.light.get(room) ?? wanted
      const lamps = near(now.lamps, wanted.lamps)
      return [room, { lamps, screens: near(now.screens, wanted.screens) }]
    })
    if (!isMoving) return
    this.setLight(new Map(light))
    if (isThere) this.stage.refreshLight()
  }

  /** Whether equipment, or a system that goes through the whole building, is looked at. */
  private get isThrough(): boolean {
    return this.open === 'equipment' || ['air', 'heat', 'cool', 'el', 'water'].includes(this.system)
  }

  private setDim(amount: number): void {
    this.dim = amount
    this.stage.setSkyDim(amount)
    if (this.shown) setDim(this.shown.model.surroundings.object, amount)
  }

  private setSnow(): void {
    if (!this.shown) return
    snowCover.value = this.snow
    const { storeys, plant } = this.shown.model
    const onRoofs = storeys.flatMap(({ roofSnow, frontSnow }) => [roofSnow, frontSnow])
    for (const snow of [...onRoofs, plant.plantSnow]) {
      snow.visible = this.snow > 0.5
    }
  }

  /** What shines there is made of the same material as in the rooms, but follows the daylight. */
  private setLampsOutside(level: number): void {
    if (level === this.lampsOutside || !this.shown) return
    this.lampsOutside = level
    const { storeys, surroundings } = this.shown.model
    for (const { shell, front } of storeys)
      for (const group of [shell, front]) setLight(group, level)
    setLight(surroundings.object, level)
  }

  private tick(seconds: number): void {
    if (!this.shown) return
    // The shaders are made in a frame without time, with all of the building in it.
    if (seconds > 0) this.moveCut(seconds)
    this.moveLight(seconds)
    this.setDetails(this.stage.isMakingShaders)
    if (!this.isStill && !this.stage.lessMotion) {
      const moved = this.furnished.map(({ crowd }) => crowd.tick(seconds))
      if (moved.includes(true)) this.stage.refreshShadow()
    }
    const { weather } = this
    const snow = weather?.snowOnGround ?? this.snow
    if (this.snow !== snow) {
      const next = this.snow + (snow - this.snow) * (1 - Math.exp(-seconds * 5))
      this.snow = Math.abs(snow - next) < 0.01 ? snow : next
      this.setSnow()
      if (this.snow === snow) this.stage.refreshLight()
    }
    const isDimmed = this.isThrough || this.system === 'temp'
    const dim = this.system === 'el' ? DIMMED_AROUND_CABLES : isDimmed ? DIMMED : 0
    if (this.dim !== dim) {
      const next = this.dim + (dim - this.dim) * (1 - Math.exp(-seconds * 6))
      this.setDim(Math.abs(dim - next) < 0.005 ? dim : next)
    }
    this.setLampsOutside(lampsOutsideAt(daytime.value))
    this.shown.falling.update(seconds, {
      snow: weather?.snow ?? 0,
      rain: weather?.rain ?? 0,
      wind: weather?.wind ?? 0,
      daylight: daytime.value * (1 - this.dim),
    })
  }
}

/**
 * The rooms in groups that share their light: each by itself, and the parts of a hall together. There
 * is no wall between those, so nobody must see where one ends. They are in the order of `rooms`.
 */
function lightGroupsOf(rooms: readonly RoomPlan[]): RoomPlan[][] {
  const groups: RoomPlan[][] = []
  const isInHall = ({ openSides }: RoomPlan) => openSides.length > 0
  for (const room of rooms) {
    const same = groups.find((group) => {
      const isHall = group.every(isInHall) && isInHall(room)
      return isHall && Math.abs((group[0]?.inside.from[1] ?? 0) - room.inside.from[1]) < 0.1
    })
    if (same) same.push(room)
    else groups.push([room])
  }
  // Parts that do not make up one block are not lit as one.
  return groups.flatMap((group) => {
    const isBlock = mergedOf(group.map(({ inside }) => inside)).length === 1
    return isBlock ? [group] : group.map((room) => [room])
  })
}

/** What the daylight must know of each room, and of the storeys that nobody has described. */
export function litRoomsOf({ rooms, hollows, turns }: Plan): LitRoom[] {
  const litRoom = (space: SpacePlan): LitRoom => ({
    inside: boxOf(blockOnStage(space.inside, turns)),
    windows: windowsOf([space], turns),
  })
  return [
    ...lightGroupsOf(rooms).map((group): LitRoom => {
      const [room] = group
      const isAlwaysLit = group.every(({ use }) => FURNITURE_SETS[use]?.isAlwaysLit)
      const [inside] = mergedOf(group.map((it) => it.inside))
      if (!room || !inside) throw new Error('A group has no room')
      return {
        inside: boxOf(blockOnStage(inside, turns)),
        windows: windowsOf(group, turns),
        ...(isAlwaysLit && { lamps: 'always-on' }),
      }
    }),
    ...hollows.map((hollow): LitRoom => ({ ...litRoom(hollow), lamps: 'dim' })),
  ]
}

/**
 * How the window area of a room is shared between the south, east, north and west side. The glass
 * between two rooms is no window, because no daylight comes in there. Parts of a hall count together.
 */
function windowsOf(spaces: readonly SpacePlan[], turns: number): [number, number, number, number] {
  const shares: [number, number, number, number] = [0, 0, 0, 0]
  VIEW_SIDES.forEach((side, i) => {
    const openings = spaces.flatMap(({ walls }) =>
      walls[side]?.isOuter ? walls[side].openings : [],
    )
    const area = openings.reduce(
      (sum, { from, to, sill, head }) => sum + (to - from) * (head - sill),
      0,
    )
    shares[(i + turns) % 4] = area
  })
  const total = shares.reduce((sum, area) => sum + area, 0)
  return total === 0 ? shares : (shares.map((area) => area / total) as typeof shares)
}

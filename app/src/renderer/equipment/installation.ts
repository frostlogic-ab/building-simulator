import { Group, type Mesh, type Object3D } from 'three/webgpu'
import type { Equipment, Model } from '../../shared/api'
import { planOf } from '../building/plan'
import { boreholesInGround, routeInGround } from '../building/routes'
import { type Materials, setLight } from '../scene/materials'
import { type Joined, joinPaint, mergePaint } from '../scene/paint'
import { airStreams, createAhu } from './ahu'
import { canAssemble, createAssembled } from './assembled'
import { createBoreholeField } from './borehole-field'
import { createBufferTank, isBufferTank } from './buffer-tank'
import { createCeilingPanel, isCeilingPanel } from './ceiling-panel'
import { createCabinet } from './cabinet'
import { createChiller, isChiller } from './chiller'
import { Crowd } from './crowd'
import { createCo2Plant } from './co2-plant'
import { createColdRoomEvaporator, isColdRoomEvaporator } from './cold-room-evaporator'
import { isCabinet, limitsOf } from './cold-goods'
import { carriedBy, type Connections, createConnections } from './connections'
import { createDistrictHeating, type InGround, isDistrictHeating } from './district-heating'
import { createDryCooler } from './dry-cooler'
import { createDuctDamper, isDuctDamper } from './duct-damper'
import { createElectric, isElectric } from './electric'
import { createElectricHeater, isElectricHeater } from './electric-heater'
import { createGasCooler } from './gas-cooler'
import type { EquipmentModel, Readings, Way } from './model'
import { turnBack } from './parts/part'
import { createPiped, isPiped } from './piped'
import { createRadiator, isRadiator } from './radiator'
import { createRefrigerationPlant, isRefrigerationPlant } from './refrigeration-plant'
import { createRoomCooler, isRoomCooler } from './room-cooler'
import { createPlainBox, createShutOffValve } from './small'
import { createSwitchboard, isSwitchboard } from './switchboard'
import { createTaps, isTaps } from './taps'
import {
  asWideAs,
  boreholesOf,
  type EquipmentType,
  isCo2Plant,
  isDryCooler,
  isGasCooler,
  isMovedByHand,
  typeIn,
} from './type'
import { createWaterMain, isWaterMain } from './water-main'

type Built = Pick<Model, 'equipment' | 'connections' | 'rooms' | 'own_equipment_types'> &
  Partial<Pick<Model, 'constructions' | 'window_types' | 'stairs'>>

/**
 * What the drawing of equipment comes from, as text. A switch that someone has turned is none of it: the
 * parts show that by themselves, and to build all of them again takes seconds.
 */
const drawnOf = (equipment: Built['equipment']): string =>
  JSON.stringify(
    equipment.map(({ protocols: _protocols, devices: _devices, settings = {}, ...it }) => ({
      ...it,
      settings: Object.entries(settings).filter(([, { value }]) => typeof value !== 'boolean'),
    })),
  )

/**
 * All equipment of a building in 3D, with its ducts, pipes and cables. It stands in the coordinates of the
 * building in metres: x to the east, y up and z to the south.
 */
export class Installation {
  readonly object = new Group()
  private models: ReadonlyMap<string, EquipmentModel> = new Map()
  private built: Built | undefined
  private connected: Connections | undefined
  private crowd: Crowd | undefined
  /** The equipment whose screens are dark, because it has no power. */
  private readonly dark = new Set<string>()

  constructor(private readonly materials: Materials) {
    this.object.name = 'installation'
  }

  /** Whether `model` has other equipment, sizes or connections than what is shown. */
  differsFrom({ equipment, connections, rooms, own_equipment_types: own }: Built): boolean {
    const { built } = this
    const isSame =
      connections === built?.connections &&
      rooms === built.rooms &&
      own === built.own_equipment_types &&
      (equipment === built.equipment || drawnOf(equipment) === drawnOf(built.equipment))
    // So that the two lists are not compared again each time.
    if (isSame) this.built = { ...built, equipment }
    return !isSame
  }

  /** Builds everything as it is in `model`, in place of what was there. */
  build(model: Built): void {
    this.object.traverse((object) => {
      if ('isMesh' in object) (object as Mesh).geometry.dispose()
    })
    this.object.clear()
    this.crowd = undefined
    this.dark.clear()
    const { equipment } = model
    const before = this.models
    this.built = model
    this.models = new Map(
      equipment.flatMap((it) => {
        const made = this.create(it, model)
        if (made?.kept) Object.assign(made.kept, before.get(it.id)?.kept)
        return made ? [[it.id, made]] : []
      }),
    )
    this.object.add(...[...this.models.values()].map(({ object }) => object))
    this.connected = createConnections(model, this.models, this.materials)
    this.object.add(this.connected.object)
    const things = [...this.models.values()].map(({ object }) => object)
    for (const it of [...things, ...this.connected.object.children]) mergePaint(it, this.materials)
    this.object.updateMatrixWorld(true)
  }

  /**
   * Adds meshes that look like many of the fixed parts together, for `Fades.join`. They are not visible
   * yet. Do it once after `build`.
   */
  join(): Joined[] {
    const things = [...this.models.values()].map(({ object }) => object)
    // Apart from each other, because the glass of the two is not always as faint.
    const joined = [things, this.connected?.object.children ?? []].flatMap((it) =>
      joinPaint(it, this.materials),
    )
    for (const { one } of joined) this.object.add(one)
    const parts = [...this.models.values()].flatMap(({ fromAfar = [] }) => fromAfar)
    this.crowd = new Crowd(parts, this.object, this.materials)
    this.object.add(this.crowd.object)
    // Only parts of a thing move, and never all of it: it is built again when it stands somewhere else.
    for (const it of [this.object, this.connected?.object, ...things]) {
      it?.updateMatrix()
      if (it) it.matrixAutoUpdate = false
    }
    return joined
  }

  get(id: string): EquipmentModel | undefined {
    return this.models.get(id)
  }

  /** Its ducts, pipes and cables. `undefined` before anything is built. */
  get connections(): Connections | undefined {
    return this.connected
  }

  /** The ways through the parts of all equipment, by the id that the core gives them. */
  get waysThroughParts(): ReadonlyMap<string, Way> {
    return new Map(
      [...this.models.values()].flatMap(({ id, ways }) =>
        Object.entries(ways).map(([way, it]): [string, Way] => [`${id}/${way}`, it]),
      ),
    )
  }

  /** Everything that can be seen, in the order of the building file. */
  get all(): EquipmentModel[] {
    return [...this.models.values()]
  }

  /** The equipment with this id, its ducts, pipes and cables, and the equipment at their other ends. */
  connectedTo(id: string): Object3D[] {
    const joined = (this.built?.connections ?? []).filter(
      ({ from, to }) => from.id === id || to.id === id,
    )
    const lines = new Set(joined.map((connection) => connection.id))
    const equipment = new Set([id, ...joined.flatMap(({ from, to }) => [from.id, to.id])])
    const drawn = this.object.getObjectByName('connections')?.children ?? []
    return [
      ...[...equipment].flatMap((it) => this.models.get(it)?.object ?? []),
      ...drawn.filter((it) => carriedBy(it).some((line) => lines.has(line))),
    ]
  }

  /** Moves everything on by so many seconds. With 0, nothing turns. */
  update(readings: Readings, seconds: number): void {
    for (const model of this.models.values()) {
      const isDark = readings.hasPower?.(model.id) === false
      if (isDark !== this.dark.has(model.id)) {
        setLight(model.object, isDark ? 0 : 1)
        if (isDark) this.dark.add(model.id)
        else this.dark.delete(model.id)
      }
      model.update(readings, seconds)
    }
  }

  /** Draws what is far from the camera together. Call it after `update`, when `seenFrom` is done too. */
  gather(): void {
    this.crowd?.update()
  }

  /** Turns everything that goes round back to where it began. */
  turnBack(): void {
    this.object.traverse(turnBack)
  }

  /** What can be seen of the equipment that changes, in words. */
  describe(): string {
    return [...this.models.values()]
      .map((model) => {
        const text = model.describe()
        // What has nothing else to tell still has a screen or a small lamp.
        const isDark = this.dark.has(model.id) && !text.includes(':')
        return isDark ? `${text}: dark, no power` : text
      })
      .filter((text) => text.includes(':'))
      .map((text) => `${text}.`)
      .join(' ')
  }

  private create(equipment: Equipment, model: Built): EquipmentModel | null {
    const type = typeIn(model, equipment.type)
    if (!type) return null
    if (isDistrictHeating(type)) {
      return createDistrictHeating(equipment, type, this.materials, inGroundOf(model))
    }
    if (boreholesOf(type)) {
      const plan = planIn(model)
      return createBoreholeField(equipment, type, this.materials, (ends, count, apart) =>
        boreholesInGround(ends, plan, count, apart),
      )
    }
    if (isDuctDamper(type)) {
      return createDuctDamper(equipment, type, this.materials, ductAt(equipment, model))
    }
    if (isWaterMain(type)) {
      return createWaterMain(equipment, type, this.materials, inGroundOf(model))
    }
    if (isCabinet(type)) {
      const isFromBelow = comesFromBelow(equipment, model)
      return createCabinet(equipment, asWideAs(type, equipment), this.materials, isFromBelow)
    }
    if (isColdRoomEvaporator(type)) {
      return createColdRoomEvaporator(equipment, type, this.materials, limitsOf(model, equipment))
    }
    return createEquipment(equipment, type, this.materials, sideOfSource(equipment, model))
  }
}

/** One piece of equipment. `side` is where the water of a valve comes from: 1 is the right. */
export function createEquipment(
  equipment: Equipment,
  usual: EquipmentType,
  materials: Materials,
  side: 1 | -1 = 1,
): EquipmentModel {
  const type = asWideAs(usual, equipment)
  if (isAirHandlingUnit(type)) return createAhu(equipment, type, materials)
  if (isDistrictHeating(type)) return createDistrictHeating(equipment, type, materials)
  if (isWaterMain(type)) return createWaterMain(equipment, type, materials)
  if (isTaps(type)) return createTaps(equipment, type, materials)
  if (isRadiator(type)) return createRadiator(equipment, type, materials)
  if (isCeilingPanel(type)) return createCeilingPanel(equipment, type, materials)
  if (isChiller(type)) return createChiller(equipment, type, materials)
  if (isRefrigerationPlant(type)) return createRefrigerationPlant(equipment, type, materials)
  if (isCabinet(type)) return createCabinet(equipment, type, materials)
  if (isCo2Plant(type)) return createCo2Plant(equipment, type, materials)
  if (isGasCooler(type)) return createGasCooler(equipment, type, materials)
  if (isColdRoomEvaporator(type)) return createColdRoomEvaporator(equipment, type, materials)
  if (isDryCooler(type)) return createDryCooler(equipment, type, materials)
  if (isRoomCooler(type)) return createRoomCooler(equipment, type, materials)
  if (boreholesOf(type)) return createBoreholeField(equipment, type, materials)
  if (isBufferTank(type)) return createBufferTank(equipment, type, materials)
  if (isPiped(type)) return createPiped(equipment, type, materials)
  if (isDuctDamper(type)) return createDuctDamper(equipment, type, materials)
  if (isValve(type)) return createShutOffValve(equipment, type, materials, side)
  if (canAssemble(type)) return createAssembled(equipment, type, materials)
  if (isSwitchboard(type)) return createSwitchboard(equipment, type, materials)
  if (isElectric(type)) return createElectric(equipment, type, materials)
  if (isElectricHeater(type)) return createElectricHeater(equipment, type, materials)
  return createPlainBox(equipment, type, materials)
}

const planIn = (model: Built) => planOf({ constructions: [], window_types: [], ...model })

/** Where pipes lie in the ground around a building. */
function inGroundOf(model: Built): InGround {
  const plan = planIn(model)
  return (end, under) => routeInGround(end, plan, under)
}

/** Whether it is a casing with parts in it that air passes one after the other. */
function isAirHandlingUnit(type: EquipmentType): boolean {
  const { shapes } = type.look
  if (!shapes.some(({ shape }) => shape === 'casing')) return false
  const passed = airStreams(type).flatMap(({ parts }) => parts)
  return shapes.some(({ shape, part }) => shape !== 'gauge' && passed.includes(part ?? ''))
}

/** Whether it is a valve that a hand turns, and nothing else. */
function isValve(type: EquipmentType): boolean {
  const { shapes } = type.look
  const isAlone = type.body.length === 1 && shapes.length === 1
  return isAlone && shapes[0]?.shape === 'valve' && isMovedByHand(type, type.body[0]?.id)
}

/** The diameter of the ducts that a damper is in, in mm. `undefined` when it is in none. */
function ductAt({ id }: Equipment, { connections }: Built): number | undefined {
  const duct = connections.find(
    ({ medium, from, to }) => medium === 'air' && (from.id === id || to.id === id),
  )
  const diameter = duct?.sizes?.['diameter']?.value
  return typeof diameter === 'number' ? diameter : undefined
}

/** Whether the pipes with refrigerant come to this equipment out of the floor. */
const comesFromBelow = ({ id }: Equipment, { connections }: Built): boolean =>
  connections.some(({ medium, route, from, to }) => {
    if (medium !== 'refrigerant' || !route || (from.id !== id && to.id !== id)) return false
    const [end, next] = from.id === id ? route : route.toReversed()
    return end !== undefined && next !== undefined && next.z_m < end.z_m
  })

/** On which side of a valve the equipment is that its water comes from. */
function sideOfSource({ id, position }: Equipment, { connections, equipment }: Built): 1 | -1 {
  const source = connections.find(({ to }) => to.id === id)?.from.id
  const x = equipment.find((it) => it.id === source)?.position.x_m ?? position.x_m
  return x >= position.x_m ? 1 : -1
}

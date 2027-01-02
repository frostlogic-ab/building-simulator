import {
  Color,
  CylinderGeometry,
  Group,
  InstancedMesh,
  Matrix4,
  Mesh,
  type Object3D,
  Quaternion,
  Vector3,
} from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { Goods } from '../building/goods'
import { randomFrom } from '../building/random'
import { colourOfGoods } from '../flows/scales'
import { box, cylinder, Parts, type Point, sphere } from '../scene/geometry'
import { type Materials, setLight, setMist, type Warmth } from '../scene/materials'
import { keepApart } from '../scene/paint'
import { formatNumber } from '../ui/format'
import { Assembly } from './assembly'
import { type CabinetLook, type Leaves, lookFor } from './cabinet-looks'
import { addMachine, drainOf } from './cabinet-machine'
import {
  caseLimits,
  caseOf,
  DEFROST,
  hasDoors,
  LAMP_WORDS,
  LAMPS,
  limitNow,
  stateOfCabinet,
} from './cold-goods'
import type { EquipmentModel, Readings } from './model'
import { ALONG_Z, count } from './parts/shapes'
import { type EquipmentType, sizesOf } from './type'

/** How wide a door opens, in radians, and how long it takes, in seconds of the picture. */
const [OPENS, TAKES] = [1.35, 0.7]
/** How long doors take to slide in when they are fitted, in seconds. */
const FITS = 1.2
/** Closer than this, all goods are drawn in full, and further away than the other only as blocks. In metres. */
const [NEAR, FAR] = [14, 17]
/** With less white than this, the glass is not seen from afar. */
const SEEN_MIST = 0.06
/** So much mist in g/m² makes two thirds of the glass white. */
const MISTY = 9
/** How much of the colour of goods comes from their temperature: when they are cold, and when too warm. */
const [LEAST_COLOUR, MOST_COLOUR] = [0.16, 0.86]
/** The goods take on more and more of it from so many K below their limit. */
const NEARS = 3
/** How often what cannot be made out from afar follows the state there, in seconds. */
const FAR_PACE = 0.1
/** How often a second the lamp blinks when goods are too warm. */
const BLINKS = 1.2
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

/** The share of the goods' colour that comes from their temperature when they are so many K over their limit. */
export function shareOfWarmth(over: number): number {
  const near = Math.min(1, Math.max(0, 1 + over / NEARS))
  return LEAST_COLOUR + (MOST_COLOUR - LEAST_COLOUR) * near
}

/** How white the glass is with so much mist on it in g/m², from 0 to 1. */
export const whiteOf = (mist: number): number => 1 - Math.exp(-Math.max(0, mist) / MISTY)

/**
 * A cabinet that keeps food cold, as in the 3D design. All of them are built here, and `lookFor` says what
 * one has that others have not. Everything that changes in it follows what the core has calculated. With
 * `fromBelow`, its pipes come out of the floor.
 */
export function createCabinet(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
  fromBelow = false,
): EquipmentModel {
  const display = caseOf(type)
  const sizes = display ? sizesOf(display, equipment) : {}
  const isFitted = hasDoors(type, equipment)
  const canBeOpen = type.sizes.some(({ id }) => id === display?.sizes['front']?.size)
  const { width_m: width, height_m: height, depth_m: depth } = type.look.size
  const look = lookFor({
    width,
    height,
    depth,
    goods: sizes['goods'] ?? 0,
    doors: Math.max(1, Math.round(sizes['doors'] ?? width * 1.3)),
    canBeOpen,
    hasDoors: isFitted,
    isFreezer: type.body.some((part) => part.type === 'defrost-heater'),
    hasCompressor: type.body.some((part) => part.type === 'compressor'),
  })
  const it = new Assembly(equipment, type, materials)
  look.body(it)
  addMachine(it, type, look, fromBelow)
  // The cable comes down at the back, and not through the glass.
  if (type.power) {
    it.ports[type.power.from] = { at: [0, look.inlet.y, look.inlet.z], towards: [0, 1, 0] }
  }
  const model = it.build()
  return new Cabinet(equipment, type, look, model, materials, isFitted).model
}

/** What moves and changes in one cabinet. */
class Cabinet {
  readonly model: EquipmentModel
  private readonly limits
  private readonly leaves: MovingLeaves
  private readonly blind: Group | undefined
  private readonly lamp: Mesh
  private readonly lampColour = new Color()
  private readonly mark: Group
  private readonly water: Water
  private readonly near: Object3D | undefined
  private readonly far: Object3D | undefined
  private readonly warmth: Warmth = { colour: new Color(), share: LEAST_COLOUR }
  private readonly lit: Mesh[] = []
  private readonly glass: Mesh[] = []
  private readonly kept: Record<string, number>
  private time = 0
  /** For how many pictures time has stood still. */
  private stood = 0
  private seen = ''
  private light = 0
  private isFar = false
  /** Whether something that is seen from afar has another place than in the last picture. */
  private hasMoved = true
  /** The time since all of it has followed the state, in seconds. */
  private waited = Infinity
  /** Whether there is no mist on the glass that is seen from afar. */
  private isClear = true
  /** What is too small to be seen from afar. */
  private readonly small: Mesh[] = []

  constructor(
    private readonly equipment: Equipment,
    private readonly type: EquipmentType,
    look: CabinetLook,
    private readonly base: EquipmentModel,
    materials: Materials,
    private readonly isFitted: boolean,
  ) {
    const { object } = base
    const { width_m: width } = type.look.size
    this.limits = caseLimits(type, equipment)
    this.kept = { fitted: isFitted ? 1 : 0 }

    const goods = new Goods('chilledGoods')
    look.stock(goods, randomFrom(seedOf(equipment.id)))
    const { object: all, pieces } = goods.build(materials)
    ;[this.near, this.far] = [pieces[0]?.near, pieces[0]?.far]

    this.leaves = new MovingLeaves(look.leaves, width, materials)
    this.blind = look.blind && blindOf(look.blind, width, materials)

    this.lamp = new Mesh(sphere(0.017, 12), materials.signal)
    this.lamp.name = 'lamp'
    this.lamp.position.set(...look.lamp)
    this.lamp.userData['signal'] = this.lampColour
    this.mark = markOf(look.mark, materials)
    this.water = new Water(look, width, materials)
    if (look.screen) {
      const screen = new Parts().add('screen', box(0.16, 0.07, 0.004), look.screen)
      object.add(...screen.build(materials).children)
    }
    object.add(all, this.leaves.object, this.lamp, this.mark)
    if (this.blind) object.add(this.blind)
    base.inside?.add(this.water.object)
    object.updateMatrixWorld(true)

    object.traverse((child) => {
      if (!(child instanceof Mesh)) return
      const mesh = child as Mesh
      if (mesh.name === 'strip' || mesh.name === 'goods') this.lit.push(mesh)
      if (mesh.name === 'caseGlass') this.glass.push(mesh)
      if (['strip', 'screen', 'lamp'].includes(mesh.name)) this.small.push(mesh)
      if (mesh.name === 'goods') mesh.userData['warmth'] = this.warmth
    })
    this.seenFrom(Infinity)
    this.keepStillFromAfar(object)

    const place = (at: Point) => new Vector3(...at).applyMatrix4(object.matrixWorld)
    const { air, goods: food, door } = look.senses
    const places: Partial<Record<string, Point>> = {
      'case-goods-temperature': food,
      'case-doors': door,
      temperature: air,
    }
    const inside = caseOf(type)?.paths['air']?.to
    this.model = {
      ...base,
      kept: this.kept,
      parts: new Map([...base.parts, [caseOf(type)?.id ?? '', base.bounds]]),
      sensors: base.sensors.map((sensor) => {
        const { measures } = type.sensors.find(({ id }) => id === sensor.id) ?? {}
        if (typeof measures !== 'object') return sensor
        const [[quantity, what] = []] = Object.entries(measures)
        const isMoved = quantity !== 'temperature' || what?.place === inside
        const at = isMoved ? places[quantity ?? ''] : undefined
        return at ? { ...sensor, at: place(at) } : sensor
      }),
      spills: {
        part: caseOf(type)?.id ?? '',
        route: look.spills.map(([y, z]) => place([0, y, z]).toArray()),
        along: new Vector3(1, 0, 0).transformDirection(object.matrixWorld).toArray(),
        wide: width - 0.2,
      },
      update: (readings, seconds) => {
        this.update(readings, seconds)
      },
      seenFrom: (metres) => {
        this.seenFrom(metres)
      },
      fromAfar: [
        ...(this.far
          ? [
              {
                own: this.far,
                canJoin: () => this.isFar,
                look: { warmth: this.warmth, light: () => this.light },
              },
            ]
          : []),
        { own: this.leaves.object, canJoin: () => this.isFar && this.kept['fitted'] === 1 },
      ],
      describe: () =>
        `${base.describe()}${base.describe().includes(':') ? ', ' : ': '}${this.seen}`,
    }
  }

  private update(readings: Readings, seconds: number): void {
    const { id } = this.equipment
    this.stood = seconds > 0 ? 0 : this.stood + 1
    // While time stands still nothing moves, so that what has changed is there at once.
    const pace = this.stood > 2 ? Infinity : seconds
    const open = readings.number(`${id}/door`) ?? 0
    this.leaves.move(this.isFitted ? open : 0, pace)
    this.fit(pace)
    // All the rest cannot be made out from afar. A store has forty cabinets, and each costs time.
    this.waited += seconds
    if (this.isFar && seconds > 0 && this.waited < FAR_PACE) return
    const passed = Number.isFinite(this.waited) ? this.waited : seconds
    this.waited = 0
    this.follow(readings, passed, pace === Infinity ? pace : passed)
  }

  /** Shows the state. `seconds` have passed since it did so last. */
  private follow(readings: Readings, seconds: number, pace: number): void {
    const { base, type } = this
    const { id } = this.equipment
    base.update(readings, seconds)
    this.time += seconds
    const numberAt = (name: string) => readings.number(`${id}/${name}`)
    const shareAt = (name: string) =>
      (numberAt(name) ?? (readings.isOn(`${id}/${name}`) ? 100 : 0)) / 100
    const hasPower = readings.hasPower?.(id) !== false

    const lighting = type.body.find((part) => part.type === 'case-lighting')
    const switchOf = (part: string | undefined) =>
      type.actuators.find(({ moves }) => part !== undefined && moves.includes(part))?.id ?? ''
    const light = hasPower ? shareAt(switchOf(lighting?.id)) : 0
    this.light = light
    for (const mesh of this.lit) setLight(mesh, light)

    const now = readings.case?.(`${id}/${caseOf(type)?.id ?? ''}`)
    const mist = now?.mist ?? 0
    for (const mesh of this.glass) setMist(mesh, whiteOf(mist))
    this.isClear = whiteOf(mist) < SEEN_MIST

    const open = numberAt('door') ?? 0
    const blind = this.isFitted ? 0 : shareAt(switchOf('night-blind'))
    if (this.blind) {
      this.blind.visible = blind > 0.01
      const high = Math.max(0.01, blind)
      if (high !== this.blind.scale.y) {
        this.blind.scale.y = high
        this.hasMoved = true
      }
    }

    const defrost = readings.status?.(`${id}/defrost`) ?? DEFROST.none
    const goods = numberAt('goods')
    const state = stateOfCabinet(
      { hasPower, isOn: readings.isOn(`${id}/on`), defrost, goods },
      this.limits,
    )
    const isTooWarm = state === 'too-warm' || state === 'off-too-warm'
    this.lampColour.set(LAMPS[state])
    // It blinks too, for those who cannot tell its colour. While time stands still, it does not.
    if (isTooWarm && seconds > 0 && (this.time * BLINKS) % 1 > 0.6)
      this.lampColour.multiplyScalar(0.15)
    const over = goods !== undefined && this.limits ? goods - limitNow(this.limits, defrost) : -10
    colourOfGoods(over, this.warmth.colour)
    this.warmth.share = shareOfWarmth(over)
    // Someone without power sees it too: the mark is not a lamp, but what the picture says of the goods.
    this.mark.visible = goods !== undefined && !!this.limits && over > 0

    const coil = type.body.find((part) => part.type === 'air-evaporator')
    const drains = readings.frost?.(`${id}/${coil?.id ?? ''}`)?.drains ?? 0
    this.water.run(drains, defrost, seconds, pace)
    this.seen = [
      `lamp ${LAMP_WORDS[state]}`,
      `lights ${light > 0.01 ? 'on' : 'off'}`,
      ...(goods === undefined
        ? []
        : [`goods at ${formatNumber(goods)} °C${over > 0 ? ' and marked as too warm' : ''}`]),
      ...(this.isFitted ? [openInWords(open), mistInWords(mist)] : ['no doors']),
      ...(blind > 0.01 ? [`night blind ${blind > 0.99 ? 'down' : 'partly down'}`] : []),
      ...(this.water.runs > 0.01 ? ['water runs from the coil'] : []),
    ].join(', ')
  }

  /** Lets doors slide in from the left, or out again. */
  private fit(seconds: number): void {
    const to = this.isFitted ? 1 : 0
    const step = seconds / FITS
    const before = this.kept['fitted'] ?? to
    const left = to - before
    const share = Math.abs(left) <= step ? to : before + Math.sign(left) * step
    if (share !== before) this.hasMoved = true
    this.kept['fitted'] = share
    this.leaves.fit(share)
  }

  /** Works out the places in it again only when it is near, or when something has moved that is seen from afar. */
  private keepStillFromAfar(object: Object3D): void {
    const update = object.updateMatrixWorld.bind(object)
    object.updateMatrixWorld = (force) => {
      if (this.isFar && !this.hasMoved && force !== true) return
      this.hasMoved = false
      update(force)
    }
  }

  private seenFrom(metres: number): void {
    const { near, far } = this
    if (!near || !far) return
    this.isFar = metres >= (this.isFar ? NEAR : FAR)
    near.visible = !this.isFar
    far.visible = this.isFar
    // Nobody sees the lamp and the strips behind the edge from there, and the glass only with mist on it.
    for (const mesh of this.small) mesh.visible = !this.isFar
    for (const mesh of this.glass) mesh.visible = !this.isFar || !this.isClear
  }
}

/** Another number for each name, so that no two cabinets have the same goods in the same places. */
const seedOf = (id: string): number =>
  Array.from(id).reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) % 2147483646, 7) + 1

function openInWords(open: number): string {
  const doors = Math.round(open)
  if (doors === 0) return 'doors closed'
  return doors === 1 ? '1 door open' : `${String(doors)} doors open`
}

function mistInWords(mist: number): string {
  if (mist < 0.5) return 'clear glass'
  return mist < MISTY ? 'a little mist on the glass' : 'mist on the glass'
}

/** The cloth of the night blind. It hangs from its top edge, so that it can be rolled down. */
function blindOf(
  { at, high }: NonNullable<CabinetLook['blind']>,
  width: number,
  materials: Materials,
): Group {
  const cloth = new Parts().add('blind', box(width - 0.12, high, 0.006), [0, -high / 2, 0])
  cloth.add('aluminium', box(width - 0.12, 0.025, 0.016), [0, -high, 0])
  const blind = cloth.build(materials)
  blind.name = 'night-blind'
  blind.position.set(...at)
  blind.visible = false
  keepApart(blind)
  return blind
}

/** A sign with a mark of exclamation: red and white, so that its shape tells as much as its colour. */
function markOf(at: Point, materials: Materials): Group {
  const sign = new Parts()
  const triangle = (size: number) =>
    new CylinderGeometry(size, size, 0.012, 3, 1).rotateY(Math.PI).rotateX(Math.PI / 2)
  const middle = 0.2
  sign.add('dark', cylinder(0.008, 0.1, 8), [0, 0.05, 0])
  sign.add('red', triangle(0.2), [0, middle, 0])
  for (const side of [-1, 1]) {
    sign.add('white', triangle(0.145), [0, middle, side * 0.004])
    sign.add('black', box(0.026, 0.085, 0.004), [0, middle + 0.022, side * 0.011])
    sign.add('black', cylinder(0.016, 0.004, 12), [0, middle - 0.046, side * 0.011], ALONG_Z)
  }
  const mark = sign.build(materials)
  mark.name = 'too-warm'
  mark.position.set(...at)
  mark.visible = false
  keepApart(mark)
  return mark
}

/** Doors that turn, or lids that slide. All of one cabinet are drawn in one go. */
class MovingLeaves {
  readonly object = new Group()
  private readonly amounts: number[]
  /** Which one opens first, second and so on. */
  private readonly order: readonly number[]

  constructor(
    private readonly leaves: Leaves,
    private readonly width: number,
    materials: Materials,
  ) {
    const parts = new Parts()
    leaves.draw(parts)
    const all = count(leaves.count)
    this.amounts = all.map(() => 0)
    // Customers open one here and one there.
    this.order = [...all.filter((i) => i % 2 === 1), ...all.filter((i) => i % 2 === 0)]
    const meshes = parts.repeat(
      materials,
      all.map((i) => new Matrix4().setPosition(...leaves.at(i))),
    )
    // A shadow is only drawn again when the sun has moved.
    for (const mesh of meshes) mesh.castShadow = false
    this.object.name = 'leaves'
    this.object.add(...meshes)
    keepApart(this.object)
  }

  /** Opens so many of them. The last one may be open only a part of the way. */
  move(open: number, seconds: number): void {
    const before = [...this.amounts]
    const step = seconds / TAKES
    this.order.forEach((leaf, i) => {
      const wanted = Math.min(1, Math.max(0, open - i))
      const now = this.amounts[leaf] ?? 0
      const left = wanted - now
      this.amounts[leaf] = Math.abs(left) <= step ? wanted : now + Math.sign(left) * step
    })
    if (this.amounts.every((amount, i) => amount === before[i])) return
    const meshes = this.object.children.filter((child) => child instanceof InstancedMesh)
    // All of them share their places.
    const [first] = meshes
    if (!first) return
    this.amounts.forEach((amount, i) => {
      first.setMatrixAt(i, placeOf(this.leaves, i, smooth(amount)))
    })
    first.instanceMatrix.needsUpdate = true
    // They reach further out than before.
    for (const mesh of meshes) mesh.boundingSphere = null
  }

  /** Shows how far they have slid in when they are fitted: 0 is not at all. */
  fit(share: number): void {
    this.object.visible = share > 0.01
    this.object.scale.x = Math.max(0.01, share)
    this.object.position.x = (-(1 - share) * this.width) / 2
  }
}

const smooth = (share: number): number => share * share * (3 - 2 * share)

function placeOf({ moves, at, wide, count: all }: Leaves, i: number, amount: number): Matrix4 {
  const place = new Matrix4()
  const [x, y, z] = at(i)
  if (moves === 'turn') return place.makeRotationY(-OPENS * amount).setPosition(x, y, z)
  // It slides over the one to its right, and the last one over the one to its left.
  const towards = i + 1 < all ? 1 : all > 1 ? -1 : 0
  return place.setPosition(x + towards * wide * amount, y, z)
}

/** The water that runs off the coil: drops under the coil, a film in the tray, and what drains. */
class Water {
  readonly object = new Group()
  /** How much runs, from 0 to 1. */
  runs = 0
  private readonly drops: InstancedMesh | undefined
  private readonly film: Group
  private time = 0
  private readonly starts: readonly (readonly [x: number, z: number, at: number])[]
  private readonly high: number

  constructor(
    private readonly look: CabinetLook,
    width: number,
    materials: Materials,
  ) {
    const { coil, tray } = look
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
    film.add('water', cylinder(0.009, tray.y, 8), [drainOf(width), tray.y / 2, tray.z])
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
    const { drops, high, look } = this
    if (!drops) return
    const [at, turn, size, place] = [new Vector3(), new Quaternion(), new Vector3(), new Matrix4()]
    this.starts.forEach(([x, z, start], i) => {
      const share = (this.time / FALLS + start) % 1
      const isThere = i < DROPS * this.runs
      at.set(x, look.tray.y + high * (1 - share * share), z)
      drops.setMatrixAt(i, place.compose(at, turn, size.setScalar(isThere ? 1 : 0)))
    })
    drops.instanceMatrix.needsUpdate = true
  }
}

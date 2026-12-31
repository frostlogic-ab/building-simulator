import {
  type BufferGeometry,
  DynamicDrawUsage,
  Group,
  InstancedBufferAttribute,
  InstancedMesh,
  Matrix4,
  Quaternion,
  Sphere,
  Vector3,
} from 'three/webgpu'
import type { Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import {
  type Detail,
  figure,
  HIP,
  type Pose,
  POSES,
  SHOULDER,
  walkingArm,
  walkingBody,
  walkingLeg,
} from './figure'
import type { Footprint } from './floor'
import { outfitOf } from './outfits'
import { outfitAt, PeopleInRoom, type RoomForPeople } from './room'
import type { Round, Walker } from './round'

/** How far a leg and an arm swing, in radians. */
const [LEG, ARM] = [0.5, 0.42]
/** The arms of someone with both hands on a trolley. */
const PUSHING = -0.95
/** The seconds from the end of a round in a room to the next one there. */
const PAUSE = 4

const NOWHERE = new Matrix4().makeScale(0, 0, 0)
const UP = new Vector3(0, 1, 0)
const ACROSS = new Vector3(1, 0, 0)
const ONE = new Vector3(1, 1, 1)

/** The same figure in many places, each with clothes of its own. All are drawn in one go. */
class Figures {
  readonly meshes: InstancedMesh[]
  private readonly outfits: InstancedBufferAttribute
  private readonly matrices: InstancedBufferAttribute

  /** Each of `shapes` is the same figure with more or fewer details. */
  constructor(
    shapes: readonly BufferGeometry[],
    most: number,
    around: Sphere,
    materials: Materials,
    name: string,
    hasShadow: boolean,
  ) {
    this.outfits = new InstancedBufferAttribute(new Float32Array(most), 1)
    this.matrices = new InstancedBufferAttribute(new Float32Array(most * 16), 16)
    this.matrices.setUsage(DynamicDrawUsage)
    this.meshes = shapes.map((shape) => {
      shape.setAttribute('outfit', this.outfits)
      const mesh = new InstancedMesh(shape, materials.person, most)
      mesh.instanceMatrix = this.matrices
      mesh.name = name
      mesh.castShadow = hasShadow
      mesh.receiveShadow = true
      // It holds for all of them, wherever they are, so that nobody has to work it out again.
      mesh.boundingSphere = around
      return mesh
    })
    this.count = 0
  }

  /** How many are drawn. */
  set count(count: number) {
    for (const mesh of this.meshes) {
      mesh.count = count
      // The glass that it can fade to shows the same people.
      for (const twin of mesh.children) {
        if (twin instanceof InstancedMesh)
          Object.assign(twin, { count, boundingSphere: mesh.boundingSphere })
      }
    }
  }

  set(index: number, place: Matrix4, outfit: number): void {
    place.toArray(this.matrices.array, index * 16)
    this.matrices.needsUpdate = true
    if (this.outfits.getX(index) === outfit) return
    this.outfits.setX(index, outfit)
    this.outfits.needsUpdate = true
  }
}

/** Someone who is on a round, and how long they have been. */
interface Away {
  readonly person: number
  readonly round: Round
  seconds: number
}

interface RoomNow {
  readonly people: PeopleInRoom
  count: number
  /** How many have found a place. */
  placed: number
  away: Away | null
  /** How many rounds began here, and the seconds until the next one. */
  rounds: number
  pause: number
}

const firstPause = (index: number) => 1.5 + ((index * 2.7) % 6)

/**
 * The people on one floor of a building: exactly as many in each room as `show` was told. In each
 * room one of them at a time may walk to something and back.
 */
export class Crowd {
  readonly object = new Group()
  private readonly rooms: readonly RoomNow[]
  private readonly still: ReadonlyMap<Pose, Figures>
  private readonly walking: { body: Figures; legs: Figures; arms: Figures } | null = null

  constructor(
    rooms: readonly RoomForPeople[],
    equipment: readonly Footprint[],
    materials: Materials,
  ) {
    this.rooms = rooms.map((room, i) => ({
      people: new PeopleInRoom(room, equipment),
      count: 0,
      placed: 0,
      away: null,
      rounds: 0,
      pause: firstPause(i),
    }))
    const around = sphereAround(rooms)
    // A room can be told to have more people than there are chairs for.
    const onFeet = rooms.reduce((sum, { most }) => sum + most, 0)
    const still = POSES.flatMap((pose): [Pose, Figures][] => {
      const places = rooms.flatMap((it) => it.places).filter((it) => it.pose === pose).length
      const most = places + (pose === 'standing' ? onFeet : 0)
      if (most === 0) return []
      const shapes = (['near', 'far'] as const).map((detail) => figure(pose, detail))
      return [[pose, new Figures(shapes, most, around, materials, 'person', true)]]
    })
    this.still = new Map(still)
    if (rooms.some(({ visits }) => visits.length > 0)) {
      // The shadows are not drawn anew in each frame, so nobody who moves has one.
      const moving = (shape: BufferGeometry, each: number, name: string) => {
        const it = new Figures([shape], each * rooms.length, around, materials, name, false)
        it.count = each * rooms.length
        return it
      }
      this.walking = {
        body: moving(walkingBody(), 1, 'person'),
        legs: moving(walkingLeg(), 2, 'limb'),
        arms: moving(walkingArm(), 2, 'limb'),
      }
    }
    const { body, legs, arms } = this.walking ?? {}
    for (const it of [...this.still.values(), body, legs, arms])
      if (it) this.object.add(...it.meshes)
    this.setDetail('near')
  }

  /**
   * Shows so many people in each room, by its id. Gives whether that changed anything. A room that
   * is not in it is empty.
   */
  show(people: (room: string) => number): boolean {
    let isChanged = false
    for (const room of this.rooms) {
      const count = Math.max(0, Math.round(people(room.people.room.id)))
      if (count === room.count) continue
      isChanged = true
      room.count = count
      // Whoever is away comes back at once when they are not one of the others any more.
      if (room.away && (room.away.person >= count || !room.people.hasRoomFor(count))) {
        this.bringBack(room)
      }
    }
    if (isChanged) this.place()
    return isChanged
  }

  /** What the people know of each room. */
  get described(): RoomForPeople[] {
    return this.rooms.map(({ people }) => people.room)
  }

  /** How many people are in the picture in each room, in the order of the rooms. */
  get shown(): { id: string; name: string; people: number }[] {
    return this.rooms.map(({ people: { room }, placed }) => ({
      id: room.id,
      name: room.name,
      people: placed,
    }))
  }

  /**
   * Lets people walk around what stands there now. Whoever is on a round is in their place again: it
   * gives whether anyone was, who needs their shadow back.
   */
  setEquipment(equipment: readonly Footprint[]): boolean {
    const wasAway = this.isAnyoneAway
    for (const room of this.rooms) {
      room.people.setEquipment(equipment)
      this.bringBack(room)
    }
    this.place()
    return wasAway
  }

  private get isAnyoneAway(): boolean {
    return this.rooms.some(({ away }) => away !== null)
  }

  /** With `all`, both are drawn, so that the shaders of both are made. */
  setDetail(detail: Detail | 'all'): void {
    for (const { meshes } of this.still.values()) {
      meshes.forEach((mesh, i) => {
        mesh.visible = detail === 'all' || detail === (i === 0 ? 'near' : 'far')
      })
    }
  }

  /**
   * Everyone is in their place again, and the first rounds begin in a moment. Gives whether anyone was
   * on a round, who needs their shadow back.
   */
  restart(): boolean {
    const wasAway = this.isAnyoneAway
    this.rooms.forEach((room, i) => {
      this.bringBack(room)
      room.rounds = 0
      room.pause = firstPause(i)
    })
    this.place()
    return wasAway
  }

  /**
   * Lets people walk on for so many seconds. Gives whether someone has got up or sat down, who takes
   * their shadow with them.
   */
  tick(seconds: number): boolean {
    const { walking } = this
    if (!walking || seconds <= 0) return false
    let isMoved = false
    for (const [i, room] of this.rooms.entries()) {
      const wasHere = room.away === null
      const away = room.away ?? this.sendOff(room, seconds)
      if (!away) continue
      away.seconds += seconds
      const isBack = away.seconds >= away.round.seconds
      if (isBack) this.bringBack(room)
      else this.putWalker(i, room, away)
      isMoved ||= wasHere || isBack
    }
    if (isMoved) this.place()
    return isMoved
  }

  /** Lets the next one go, when it is time for that. */
  private sendOff(room: RoomNow, seconds: number): Away | null {
    room.pause -= seconds
    if (room.pause > 0) return null
    room.pause = PAUSE
    const next = room.people.nextRound(room.count, room.rounds)
    if (!next) return null
    room.rounds += 1
    room.away = { ...next, seconds: 0 }
    return room.away
  }

  private bringBack(room: RoomNow): void {
    if (!room.away) return
    room.away = null
    room.pause = PAUSE
    this.hideWalker(this.rooms.indexOf(room))
  }

  /** Puts everyone who is not on a round in their place. */
  private place(): void {
    const counts = new Map<Pose, number>()
    this.rooms.forEach((room, i) => {
      const { people, count, away } = room
      const { height } = people.room
      const places = people.placesFor(count)
      room.placed = places.length
      places.forEach((place, k) => {
        const index = counts.get(place.pose) ?? 0
        counts.set(place.pose, index + 1)
        const [x, z] = place.at
        const at = matrixAt([x, height, z], place.turn)
        const outfit = outfitAt(place, outfitOf(i * 3 + k))
        this.still.get(place.pose)?.set(index, away?.person === k ? NOWHERE : at, outfit)
      })
    })
    for (const [pose, figures] of this.still) figures.count = counts.get(pose) ?? 0
  }

  private putWalker(index: number, { people }: RoomNow, { person, round, seconds }: Away): void {
    if (!this.walking) return
    const { body, legs, arms } = this.walking
    const { height } = people.room
    const { at, turn, stride, manner }: Walker = round.at(seconds)
    const place = people.placesFor(person + 1)[person]
    const usual = outfitOf(index * 3 + person)
    const outfit = place ? outfitAt(place, usual) : usual
    const whole = matrixAt([at[0], height, at[1]], turn)
    body.set(index, whole, outfit)
    for (const [k, side] of [-1, 1].entries()) {
      const leg = limbAt(HIP, side, side * stride * LEG)
      legs.set(index * 2 + k, leg.premultiply(whole), outfit)
      const swing = manner === 'pushing' ? PUSHING : -side * stride * ARM
      arms.set(index * 2 + k, limbAt(SHOULDER, side, swing).premultiply(whole), outfit)
    }
  }

  private hideWalker(index: number): void {
    if (!this.walking) return
    const { body, legs, arms } = this.walking
    body.set(index, NOWHERE, 0)
    for (const it of [legs, arms]) {
      it.set(index * 2, NOWHERE, 0)
      it.set(index * 2 + 1, NOWHERE, 0)
    }
  }
}

const matrixAt = (at: Point, turn: number): Matrix4 =>
  new Matrix4().compose(new Vector3(...at), new Quaternion().setFromAxisAngle(UP, turn), ONE)

const limbAt = ([x, y, z]: Point, side: number, swing: number): Matrix4 =>
  new Matrix4().compose(
    new Vector3(side * x, y, z),
    new Quaternion().setFromAxisAngle(ACROSS, swing),
    ONE,
  )

/** Around everyone who can be in these rooms. */
function sphereAround(rooms: readonly RoomForPeople[]): Sphere {
  const corners = rooms.flatMap(({ area: { from, to }, height }) => [
    new Vector3(from[0], height, from[1]),
    new Vector3(to[0], height + 2, to[1]),
  ])
  return new Sphere().setFromPoints(corners)
}

import type { Group, Object3D } from 'three/webgpu'
import type { Parts, Point } from '../../scene/geometry'
import type { Materials } from '../../scene/materials'
import { keepApart } from '../../scene/paint'

/** What the lamp of a piece of equipment tells. */
export type Status = 'running' | 'stopped' | 'frost' | 'dead'

/** How large something is, in metres. The air in a unit goes along its length. */
export interface Extent {
  length: number
  height: number
  /** From the front to the back. */
  width: number
}

/** What a part is made for. A part uses what matters to it, and leaves the rest. */
export interface PartRequest {
  /** The sizes of the part in equipment.json, by id and in the units used there. */
  sizes: Readonly<Record<string, number>>
  /** The space that the equipment has for it. Something like a filter fills all of it. */
  room: Extent
  /** Which way the air goes: 1 to the right, as seen from the front, and -1 to the left. */
  flow: 1 | -1
  /** Whether a person moves it, instead of a motor. */
  byHand: boolean
  /** Where one door ends and the next one begins, for a casing. */
  doors: readonly number[]
  /** What a machine is painted in, when its equipment has more than one kind of it. */
  paint?: 'blue' | 'navy'
}

/** What moves a part. */
export interface PartState {
  /** From 0 to 1: the share of its full speed, how far it is open, what a gauge shows, or l/s for a meter. */
  position: number
  status: Status
  /** The share of the room between its fins that frost takes, from 0 to 1. */
  frost?: number
  /** How high the liquid in a receiver stands, from 0 to 1. */
  level?: number
}

/**
 * One part of a piece of equipment. All parts work the same way, so equipment can be put together
 * from any of them. Its middle is at zero, with x to the right, y up and z to the front.
 */
export interface Part {
  readonly object: Object3D
  readonly extent: Extent
  /** How much longer it is than what equipment.json leaves room for. */
  readonly longerBy: number
  /** Where pipes join it. */
  readonly ports: Readonly<Record<string, Point>>
  /** Shows the state, so many seconds after the last time. */
  show(state: PartState, seconds: number): void
  /** What can be seen of its state now, in words. It is empty for a part that never changes. */
  readonly seen: string
}

export type MakePart = (request: PartRequest, materials: Materials) => Part

/** A part that stands still. */
export function stillPart(object: Object3D, extent: Extent): Part {
  return { object, extent, longerBy: 0, ports: {}, show: () => undefined, seen: '' }
}

/** Puts what moves by itself into the group of a part. */
export function addMoving(
  group: Group,
  name: string,
  parts: Parts,
  materials: Materials,
  at: Point = [0, 0, 0],
): Group {
  const moving = parts.build(materials)
  moving.name = name
  moving.position.set(...at)
  keepApart(moving)
  // Shadows are only drawn again when the sun has moved, so this one would stand still.
  for (const mesh of moving.children) mesh.castShadow = false
  group.add(moving)
  return moving
}

/** The same for what tells a state, such as the needle of a gauge. It is seen for as long as what stands still. */
export function addTelling(...given: Parameters<typeof addMoving>): Group {
  const moving = addMoving(...given)
  for (const mesh of moving.children) mesh.userData['seenFromAfar'] = true
  return moving
}

/** `open`, `closed` or how far, for something that opens and closes. */
export function openness(position: number): string {
  if (position < 0.01) return 'closed'
  if (position > 0.99) return 'open'
  return 'partly open'
}

/** Turns something that has a `Turning` back to where it began. */
export function turnBack({ rotation, userData }: Object3D): void {
  const axis = userData['turnsAround'] as 'x' | 'y' | 'z' | undefined
  if (axis) rotation[axis] = 0
}

/** Keeps the angle of something that turns. It begins at 0. */
export class Turning {
  private rate = 0

  /** `fullSpeed` is how fast it turns in the picture at full speed, in radians a second. */
  constructor(
    private readonly object: Object3D,
    private readonly axis: 'x' | 'y' | 'z',
    private readonly fullSpeed: number,
  ) {
    object.userData['turnsAround'] = axis
  }

  turn(position: number, seconds: number): void {
    if (seconds <= 0) return
    const before = this.object.rotation[this.axis]
    this.object.rotation[this.axis] = (before + position * this.fullSpeed * seconds) % (2 * Math.PI)
    this.rate = position
  }

  get seen(): string {
    return Math.abs(this.rate) < 0.001 ? 'standing still' : 'turning'
  }
}

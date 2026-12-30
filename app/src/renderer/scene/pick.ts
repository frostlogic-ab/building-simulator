import {
  type Box3,
  type PerspectiveCamera,
  type Ray,
  Raycaster,
  Vector2,
  Vector3,
} from 'three/webgpu'
import { html, svg } from '../ui/dom'
import { isSame, type Selection } from '../ui/view'
import { spotOf } from './camera'

/** Something in the building that the user can choose. */
export interface Target extends Selection {
  readonly name: string
  readonly box: Box3
  /** The room that a piece of equipment is in, if any. */
  readonly room?: string | undefined
}

/** Small things can be hit from so far beside them, for each metre of distance: about 6 pixels. */
const REACH = 0.004

/** A pointer that moves further than this between down and up, in pixels, turns the camera. */
const STILL = 5

/** How often to look for what is under the pointer, in seconds. */
const INTERVAL = 0.06

/**
 * What a ray from the camera meets first. Equipment goes before the room around it. A room hides
 * the equipment behind it, except when `onlyEquipment` is left solid.
 */
export function pick(ray: Ray, targets: readonly Target[], onlyEquipment: boolean): Target | null {
  const at = new Vector3()
  const distanceTo = (box: Box3): number => {
    if (box.containsPoint(ray.origin)) return 0
    return ray.intersectBox(box, at) ? at.distanceTo(ray.origin) : Infinity
  }
  const nearest = (hits: { target: Target; distance: number }[]) =>
    hits
      .filter(({ distance }) => distance < Infinity)
      .reduce<(typeof hits)[number] | null>(
        (best, hit) => (best && best.distance <= hit.distance ? best : hit),
        null,
      )

  const room = onlyEquipment
    ? null
    : nearest(
        targets
          .filter(({ kind }) => kind === 'room')
          .map((target) => ({ target, distance: distanceTo(target.box) })),
      )
  const equipment = nearest(
    targets
      .filter(({ kind }) => kind === 'equipment')
      .map((target) => {
        const away = target.box.getCenter(new Vector3()).distanceTo(ray.origin)
        return { target, distance: distanceTo(target.box.clone().expandByScalar(away * REACH)) }
      })
      .filter(({ target, distance }) => {
        if (onlyEquipment) return true
        if (target.room !== undefined) return target.room === room?.target.id
        return !room || distance < room.distance
      }),
  )
  return (equipment ?? room)?.target ?? null
}

/** The lines of the brackets at the corners of a box, like those in a viewfinder. */
export function bracketsOf({ min, max }: Box3): [Vector3, Vector3][] {
  const size = [max.x - min.x, max.y - min.y, max.z - min.z] as const
  const length = Math.min(0.4, Math.min(...size) * 0.35 + 0.06)
  // On something small, the brackets would else meet and become a box.
  const along = size.map((edge) => Math.min(length, edge * 0.3))
  const lines: [Vector3, Vector3][] = []
  for (const x of [0, 1]) {
    for (const y of [0, 1]) {
      for (const z of [0, 1]) {
        const corner = new Vector3(x ? max.x : min.x, y ? max.y : min.y, z ? max.z : min.z)
        const inwards = [x ? -1 : 1, y ? -1 : 1, z ? -1 : 1] as const
        for (const axis of [0, 1, 2] as const) {
          const end = corner.clone()
          end.setComponent(
            axis,
            corner.getComponent(axis) + inwards[axis] * (along[axis] ?? length),
          )
          lines.push([corner, end])
        }
      }
    }
  }
  return lines
}

/** A part of equipment that the user can point at, such as `chiller-1/compressor`. */
export interface PartTarget {
  readonly id: string
  readonly box: Box3
}

/** The part that a ray from the camera meets first. */
export function pickPart(ray: Ray, parts: readonly PartTarget[]): string | null {
  const at = new Vector3()
  let best: { id: string; distance: number } | null = null
  for (const { id, box } of parts) {
    const distance = ray.intersectBox(box, at)?.distanceTo(ray.origin) ?? Infinity
    if (distance < (best?.distance ?? Infinity)) best = { id, distance }
  }
  return best?.id ?? null
}

/** Around equipment, close to something small, but inside the walls of a room. */
function aroundOf({ kind, box }: Target): Box3 {
  if (kind === 'room') return box.clone().expandByScalar(-0.04)
  const { x, y, z } = box.getSize(new Vector3())
  return box.clone().expandByScalar(Math.min(0.06, Math.max(x, y, z) * 0.1))
}

export interface Choices {
  targets(): readonly Target[]
  selected(): Selection | null
  choose(selection: Selection | null): void
  /** The parts of what is selected that can be pointed at one by one. */
  parts(): readonly PartTarget[]
  /** The part that the user points at, here or elsewhere. */
  pointedPart(): string | null
  pointAt(part: string | null): void
  /** Whether the pointer is for something else now. */
  isOff(): boolean
}

/**
 * Lets the user point at equipment and rooms in the picture and choose them. Brackets show what is
 * under the pointer and what is chosen. A click on nothing chooses nothing.
 */
export class Picker {
  /** The brackets. They belong on top of the canvas. */
  readonly element: HTMLElement
  private readonly raycaster = new Raycaster()
  private readonly selectedLines = svg('path', { class: 'selected' })
  private readonly hoveredLines = svg('path', { class: 'hovered' })
  private readonly partLines = svg('path', { class: 'part' })
  private pointer: { x: number; y: number } | null = null
  private pressed: { x: number; y: number } | null = null
  private hasMoved = false
  private waited = 0
  private under: Target | null = null

  constructor(
    private readonly canvas: HTMLCanvasElement,
    private readonly camera: PerspectiveCamera,
    private readonly choices: Choices,
  ) {
    this.element = html(
      'div',
      { id: 'brackets', 'aria-hidden': 'true' },
      svg('svg', {}, this.hoveredLines, this.selectedLines, this.partLines),
    )
    canvas.addEventListener('pointerdown', ({ offsetX: x, offsetY: y }) => {
      this.pressed = { x, y }
      this.hasMoved = false
    })
    canvas.addEventListener('pointermove', ({ offsetX: x, offsetY: y }) => {
      const { pressed } = this
      if (pressed && Math.hypot(x - pressed.x, y - pressed.y) > STILL) this.hasMoved = true
      this.pointer = { x, y }
    })
    for (const end of ['pointerup', 'pointercancel']) {
      addEventListener(end, () => {
        this.pressed = null
      })
    }
    canvas.addEventListener('pointerleave', () => {
      this.pointer = null
      this.hover(null)
      choices.pointAt(null)
    })
    canvas.addEventListener('click', ({ offsetX: x, offsetY: y }) => {
      if (this.hasMoved || choices.isOff()) return
      const target = this.at({ x, y })
      choices.choose(target && { kind: target.kind, id: target.id })
    })
  }

  /** What is under the pointer. */
  get hovered(): Target | null {
    return this.under
  }

  /** Follows the pointer and the camera. Call it before each frame. */
  tick(seconds: number): void {
    this.waited += seconds
    // Not only when the pointer moves, because the camera can move under it.
    if (this.pointer && !this.pressed && this.waited > INTERVAL) {
      this.waited = 0
      const isOff = this.choices.isOff()
      this.hover(isOff ? null : this.at(this.pointer))
      this.choices.pointAt(isOff ? null : pickPart(this.raycaster.ray, this.choices.parts()))
    }
    const targets = this.choices.targets()
    const chosen = this.choices.selected()
    const selected = targets.find((target) => isSame(target, chosen))
    // What was hovered may be gone, or have another size now.
    const hovered = this.under && targets.find((target) => isSame(target, this.under))
    this.draw(this.selectedLines, selected && aroundOf(selected))
    this.draw(this.hoveredLines, hovered && hovered !== selected ? aroundOf(hovered) : undefined)
    const pointed = this.choices.pointedPart()
    const part =
      pointed === null ? undefined : this.choices.parts().find(({ id }) => id === pointed)
    this.draw(this.partLines, part?.box)
  }

  private at({ x, y }: { x: number; y: number }): Target | null {
    const { clientWidth, clientHeight } = this.canvas
    const pointer = new Vector2((x / clientWidth) * 2 - 1, 1 - (y / clientHeight) * 2)
    this.raycaster.setFromCamera(pointer, this.camera)
    // Around open equipment, the rooms are only glass. So a click beside it closes it.
    const isOpen = this.choices.selected()?.kind === 'equipment'
    return pick(this.raycaster.ray, this.choices.targets(), isOpen)
  }

  private hover(target: Target | null): void {
    this.under = target
    this.canvas.classList.toggle('over-target', target !== null)
  }

  private draw(path: SVGPathElement, box: Box3 | null | undefined): void {
    const size = { width: this.canvas.clientWidth, height: this.canvas.clientHeight }
    const lines = box ? bracketsOf(box) : []
    const drawn = lines
      .map(([from, to]) => {
        const [a, b] = [spotOf(from, this.camera, size), spotOf(to, this.camera, size)]
        if (!a || !b) return ''
        return `M${a.x.toFixed(1)} ${a.y.toFixed(1)}L${b.x.toFixed(1)} ${b.y.toFixed(1)}`
      })
      .join('')
    if (path.getAttribute('d') !== drawn) path.setAttribute('d', drawn)
  }
}

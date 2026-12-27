import { type PerspectiveCamera, Raycaster, Vector2 } from 'three/webgpu'
import type { Equipment, Room } from '../../shared/api'
import { createEquipment } from '../equipment/installation'
import { inLibrary, type LibraryItem } from '../equipment/library'
import { asWideAs } from '../equipment/type'
import { Guide } from '../scene/guide'
import type { Materials } from '../scene/materials'
import type { Stage } from '../scene/stage'
import type { Building } from '../state/building'
import { html, setText } from '../ui/dom'
import type { Placing, View } from '../ui/view'
import {
  firstPlace,
  type Footprint,
  footprintOf,
  type Found,
  type Line,
  placeAfterStep,
  placeAlong,
} from './place'

/** A pointer that moves further than this between down and up, in pixels, turns the camera. */
const STILL = 5
/** How far an arrow key moves the equipment, in metres. */
const STEP = 0.25

const ARROWS: Partial<Record<string, readonly [right: number, front: number]>> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
}

export interface PlacingChoices {
  building(): Building | undefined
  /** The rooms that are in the picture. */
  rooms(): readonly Room[]
  /** Which way equipment looks to face the user, in degrees as in the building file. */
  front(): number
  /** The user has chosen this place. */
  place(placing: Placing, place: Extract<Found, { place: unknown }>['place']): void
}

/**
 * Lets the user choose where equipment is to stand, as long as `view.placing` says so. A see-through
 * model follows the pointer, and a click puts it there. The arrow keys and Enter do the same.
 */
export class PlacingView {
  /** Says what to do, and why it cannot stand where the user points. */
  readonly element = html('p', { id: 'placing', role: 'status' })
  private readonly guide = new Guide()
  private readonly raycaster = new Raycaster()
  private readonly camera: PerspectiveCamera
  private shown: Placing | null = null
  private found: Found | null = null
  private pressed: { x: number; y: number } | null = null
  private hasMoved = false

  constructor(
    stage: Stage,
    private readonly materials: Materials,
    private readonly canvas: HTMLCanvasElement,
    private readonly view: View,
    private readonly choices: PlacingChoices,
  ) {
    this.camera = stage.rig.camera
    this.element.hidden = true
    stage.addGuide(this.guide.object)
    view.subscribe(() => {
      this.follow()
    })
    canvas.addEventListener('pointerdown', ({ offsetX: x, offsetY: y }) => {
      this.pressed = { x, y }
      this.hasMoved = false
    })
    canvas.addEventListener('pointermove', ({ offsetX: x, offsetY: y }) => {
      const { pressed } = this
      if (pressed && Math.hypot(x - pressed.x, y - pressed.y) > STILL) this.hasMoved = true
      // While the camera turns, it stays where it is in the building.
      if (this.shown && !this.hasMoved) this.pointAt(x, y)
    })
    addEventListener('pointerup', () => {
      this.pressed = null
      // The click comes after this, and must still know.
      setTimeout(() => {
        this.hasMoved = false
      })
    })
    canvas.addEventListener('click', ({ offsetX: x, offsetY: y }) => {
      if (!this.shown || this.hasMoved) return
      this.pointAt(x, y)
      this.finish()
    })
    // Before the camera and all others get the key.
    addEventListener(
      'keydown',
      (event) => {
        if (this.shown && this.pressKey(event)) {
          event.preventDefault()
          event.stopImmediatePropagation()
        }
      },
      { capture: true },
    )
  }

  private follow(): void {
    const { placing } = this.view
    if (placing === this.shown) return
    this.shown = placing
    this.element.hidden = !placing
    this.canvas.classList.toggle('placing', placing !== null)
    this.guide.clear()
    this.guide.object.visible = false
    const item = this.itemOf(placing)
    const rooms = this.choices.rooms()
    if (!placing || !item) return
    const example = this.exampleOf(placing)
    const model = createEquipment(example, item.type, this.materials)
    model.object.position.set(0, 0, 0)
    model.object.rotation.set(0, 0, 0)
    this.guide.setModel(model.object)
    const { room, position, rotation_deg } = example
    this.show(
      room === undefined
        ? firstPlace(rooms, this.footprintOf(placing, item), this.choices.front())
        : { place: { room, position, rotation_deg } },
    )
    // The arrow keys then move it.
    this.canvas.focus({ preventScroll: true })
  }

  private itemOf(placing: Placing | null): LibraryItem | undefined {
    const model = this.choices.building()?.model
    return placing && model ? inLibrary(model, placing.type, placing.version) : undefined
  }

  /** What it looks like: as the one that is moved, or as a new one. */
  private exampleOf(placing: Placing): Equipment {
    const { type, moving } = placing
    const sizes = this.itemOf(placing)?.version?.sizes
    const moved = this.choices.building()?.model.equipment.find(({ id }) => id === moving)
    return (
      moved ?? {
        id: 'example',
        name: '',
        type,
        position: { x_m: 0, y_m: 0, z_m: 0 },
        rotation_deg: 0,
        ...(sizes && { sizes }),
      }
    )
  }

  /** The room that it takes. One that is moved keeps its sizes. */
  private footprintOf(placing: Placing, { type }: LibraryItem): Footprint {
    return footprintOf(asWideAs(type, this.exampleOf(placing)).look)
  }

  private pointAt(x: number, y: number): void {
    const { shown } = this
    const rooms = this.choices.rooms()
    const item = this.itemOf(shown)
    if (!shown || !item) return
    const { clientWidth, clientHeight } = this.canvas
    const pointer = new Vector2((x / clientWidth) * 2 - 1, 1 - (y / clientHeight) * 2)
    this.raycaster.setFromCamera(pointer, this.camera)
    const { origin, direction } = this.raycaster.ray
    const line: Line = {
      from: [origin.x, -origin.z, origin.y],
      towards: [direction.x, -direction.z, direction.y],
    }
    this.show(placeAlong(line, rooms, this.footprintOf(shown, item), this.choices.front()))
  }

  /** Whether the key was for this. */
  private pressKey({ key, target }: KeyboardEvent): boolean {
    if (key === 'Escape') {
      this.view.placing = null
      return true
    }
    if (target !== this.canvas && target !== document.body) return false
    if (key === 'Enter') {
      this.finish()
      return true
    }
    const arrow = ARROWS[key]
    if (!arrow) return false
    this.moveBy(...arrow)
    return true
  }

  private moveBy(right: number, front: number): void {
    const rooms = this.choices.rooms()
    const { shown } = this
    const item = this.itemOf(shown)
    if (!shown || !item) return
    const turned = this.choices.front()
    const place = this.found && 'place' in this.found ? this.found.place : null
    const room = rooms.find(({ id }) => id === place?.room)
    const size = this.footprintOf(shown, item)
    if (!place || !room) {
      this.show(firstPlace(rooms, size, turned))
      return
    }
    // Degrees go from south, where nothing is turned, towards the east.
    const angle = (turned * Math.PI) / 180
    const [sin, cos] = [Math.sin(angle), Math.cos(angle)]
    const step = {
      x: STEP * (right * cos + front * sin),
      y: STEP * (right * sin - front * cos),
    }
    const next = placeAfterStep(room, place, step, size, turned)
    // At a wall it stays where it is.
    if ('place' in next) this.show(next)
  }

  private show(found: Found): void {
    this.found = found
    const { object } = this.guide
    const { shown } = this
    object.visible = 'place' in found
    this.canvas.classList.toggle('no-place', 'refusal' in found)
    if ('place' in found) {
      const { room, position, rotation_deg: turned } = found.place
      const floor = this.choices.rooms().find(({ id }) => id === room)?.position.z_m
      // The ring lies on the floor, also when the equipment hangs above it.
      const low = floor ?? position.z_m
      this.guide.lift(position.z_m - low)
      object.position.set(position.x_m, low, -position.y_m)
      object.rotation.y = (turned * Math.PI) / 180
    }
    const does = shown?.moving === undefined ? 'place' : 'move'
    const text = 'place' in found ? `Click a floor in the building to ${does} it` : found.refusal
    setText(this.element, `${text}. Esc cancels.`)
  }

  private finish(): void {
    const { shown, found } = this
    if (!shown || !found || !('place' in found)) return
    this.view.placing = null
    this.choices.place(shown, found.place)
  }
}

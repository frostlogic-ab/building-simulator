import type { PerspectiveCamera, Vector3 } from 'three/webgpu'
import { roomTemperature } from '../building/conditions'
import { hasCable, isLighting, isSockets, powerThrough } from '../equipment/electricity'
import type { SensorPlace } from '../equipment/model'
import { isSwitchboard } from '../equipment/switchboard'
import { litresIn, tapsOf, tapWaterOf } from '../equipment/tap-water'
import { typeIn, typeOf, waitsFor } from '../equipment/type'
import { cssColour } from '../flows/scales'
import { type Spot, spotOf } from '../scene/camera'
import type { Building } from '../state/building'
import { words } from './details/words'
import { html, setText, svg } from './dom'
import { formatNumber, formatPower, formatTemperature } from './format'
import { equipmentIn, type SystemId } from './systems'
import type { Selection } from './view'
import './labels.css'

export interface Size {
  width: number
  height: number
}

/** A label in the picture, in CSS pixels. */
export interface Box extends Size {
  left: number
  top: number
}

/** The room that the panels leave free, from the upper left corner of the picture. */
export interface Area {
  left: number
  right: number
  top: number
  bottom: number
}

export const TAG_HEIGHT = 19
/** The size of the label of a sensor, as in labels.css. */
export const SENSOR_SIZE: Size = { width: 128, height: 44 }

/** The least distance between two labels. */
const GAP = 4
/** From one label of a sensor to the next, where there is room for it. */
const ROW = 50
/** How far the labels of the sensors stand from what they point at. */
const AWAY = 60
/** From the labels to the edge of the free area. */
const EDGE = 14
/** How often the values change, in seconds, so that they can be read. */
const READABLE = 0.18

/** A sensor can tell more than anyone can read while it changes. */
const MOST_DECIMALS = 2

export interface SensorLabel {
  /** Its id in equipment.json. */
  readonly id: string
  readonly name: string
  readonly value: string
}

/** What the sensors of a piece of equipment report. That is not always what is true. */
export function sensorLabels({ model, points }: Building, equipment: string): SensorLabel[] {
  return (typeOf(model, equipment)?.sensors ?? []).map(({ id, accuracy: { rounding } }) => {
    const point = `${equipment}/${id}`
    const unit = model.points.find((it) => it.id === point)?.range?.unit ?? ''
    const measured = points.get(point)?.measured
    const decimals =
      rounding > 0 ? Math.min(MOST_DECIMALS, Math.max(0, Math.ceil(-Math.log10(rounding)))) : 1
    const value =
      typeof measured === 'number' ? `${formatNumber(measured, decimals)} ${unit}`.trimEnd() : '–'
    return { id, name: words(id), value }
  })
}

/** The points that say most about equipment in a system. Its tag shows the first one that it has. */
const KEY_POINTS: Partial<Record<SystemId, readonly string[]>> = {
  air: ['air-flow'],
  heat: ['heating-valve', 'building-supply'],
  cool: [
    'cold-water-out',
    'air-out',
    'room-air',
    'chilled-pressure',
    'bottom',
    'brine-out',
    'heat-to-room',
    'from-tank',
    'cooled-gas',
  ],
  el: ['power'],
  water: ['hot-water'],
}

function keyValue(building: Building, system: SystemId, equipment: string): string {
  const { model, points } = building
  if (waitsFor(model, equipment).length > 0) return 'Not connected'
  if (system === 'water') {
    // Where the water comes in and where it leaves, how much of it does says most.
    const here = tapWaterOf(model).fromStreet.filter((it) => it.startsWith(`${equipment}/`))
    const ends = [...here, ...tapsOf(model, equipment)]
    if (ends.length > 0) return `${formatNumber(litresIn(building.flows, ends) * 60, 1)} l/min`
  }
  const keys = KEY_POINTS[system]?.map((key) => `${equipment}/${key}`) ?? []
  const point = keys.find((key) => typeof points.get(key)?.measured === 'number')
  const measured = point === undefined ? undefined : points.get(point)?.measured
  if (typeof measured !== 'number') {
    // Lamps, sockets and small devices do not measure their power, but their cable tells it.
    const isKnown = system === 'el' && building.electricity.size > 0 && hasCable(model, equipment)
    return isKnown ? formatPower(powerThrough(building, equipment)) : ''
  }
  const unit = model.points.find(({ id }) => id === point)?.range?.unit ?? ''
  return `${formatNumber(measured, unit === 'kW' || unit === '°C' ? 1 : 0)} ${unit}`
}

/**
 * The equipment that has a tag in the electricity: the boards, what measures its power, and the
 * machines that need all three phases. The boards come first, and then what takes most. Lamps,
 * sockets and small devices are too many.
 */
function electricTags(building: Building): string[] {
  const { model } = building
  const known = new Set(model.points.map(({ id }) => id))
  return model.equipment
    .map(({ id, type }) => {
      const found = typeIn(model, type)
      const isBoard = found !== undefined && isSwitchboard(found)
      const isMachine = found?.power?.phases === 'three' && !isLighting(found) && !isSockets(found)
      const isShown = isBoard || isMachine || known.has(`${id}/power`)
      return { id, isBoard, isShown, power: powerThrough(building, id) }
    })
    .filter(({ isShown }) => isShown)
    .sort((a, b) => Number(b.isBoard) - Number(a.isBoard) || b.power - a.power)
    .map(({ id }) => id)
}

/** What the name of a room or of equipment is written on. */
export interface Tag extends Selection {
  readonly name: string
  readonly value: string
}

/**
 * The tags to show, the most important ones first: what is under the pointer, the rooms, and the
 * equipment of the chosen system. Open equipment has the values of its sensors instead. In the
 * electricity a room has none, because its temperature says nothing there.
 */
export function tagsOf(
  building: Building,
  system: SystemId,
  selected: Selection | null,
  hovered: Selection | null,
): Tag[] {
  const { model } = building
  const isOpen = selected?.kind === 'equipment'
  const isElectric = system === 'el'
  const inSystem = isOpen ? [] : isElectric ? electricTags(building) : equipmentIn(building, system)
  const order = new Map(inSystem.map((id, i) => [id, isElectric ? i : 0]))
  const isPointedAt = (id: string) =>
    hovered?.kind === 'equipment' && hovered.id === id && !(isOpen && selected.id === id)
  const equipment = model.equipment
    .filter(({ id }) => order.has(id) || isPointedAt(id))
    .map(({ id, name }): Tag => {
      return { kind: 'equipment', id, name, value: keyValue(building, system, id) }
    })
    // A value tells more than a name alone, where there is no room for both.
    .sort(
      (a, b) =>
        Number(isPointedAt(b.id)) - Number(isPointedAt(a.id)) ||
        (order.get(a.id) ?? 0) - (order.get(b.id) ?? 0) ||
        Number(b.value !== '') - Number(a.value !== ''),
    )
  if (isOpen || isElectric || system === 'none') return equipment
  const rooms = model.rooms.map(({ id, name }): Tag => {
    // The picture shows the true state of the building, and this is a part of it.
    const celsius = roomTemperature(building, id)
    const value = celsius === undefined ? '' : formatTemperature(celsius)
    return { kind: 'room', id, name, value }
  })
  const first = equipment.filter(({ id }) => isPointedAt(id))
  return [...first, ...rooms, ...equipment.slice(first.length)]
}

const clamp = (value: number, from: number, to: number) => Math.max(from, Math.min(to, value))

const overlap = (a: Box, b: Box): boolean =>
  a.left < b.left + b.width + GAP &&
  b.left < a.left + a.width + GAP &&
  a.top < b.top + b.height + GAP &&
  b.top < a.top + a.height + GAP

export interface PlacedTag {
  readonly kind: Selection['kind']
  /** The lower left corner of a room, or a place above equipment. */
  readonly at: Vector3
  readonly width: number
}

/**
 * Where the tags go in a picture of this size. All of a tag is in the free `area`, and one that is
 * just over its edge moves in. A tag that would be on top of one before it, or of something in
 * `taken`, is not shown: it gets `null`.
 */
export function placeTags(
  tags: readonly PlacedTag[],
  camera: PerspectiveCamera,
  size: Size,
  area: Area,
  taken: readonly Box[] = [],
): (Box | null)[] {
  const used = [...taken]
  return tags.map(({ kind, at, width }) => {
    const spot = spotOf(at, camera, size)
    if (!spot) return null
    const [left, top] = [kind === 'room' ? spot.x : spot.x - width / 2, spot.y - TAG_HEIGHT - 2]
    const isInArea =
      left > area.left - width &&
      left < area.right &&
      top > area.top - TAG_HEIGHT &&
      top < area.bottom &&
      width <= area.right - area.left
    if (!isInArea) return null
    const box = {
      left: clamp(left, area.left, area.right - width),
      top: clamp(top, area.top, area.bottom - TAG_HEIGHT),
      width,
      height: TAG_HEIGHT,
    }
    if (used.some((other) => overlap(box, other))) return null
    used.push(box)
    return box
  })
}

export interface PlacedSensor extends Box {
  readonly side: 'left' | 'right'
  /** Where the sensor is in the picture. */
  readonly spot: Spot
}

/**
 * Puts the labels of sensors in a column on each side of the equipment, in the order in which their
 * lines do not cross. They also stay beside what is at `around`, where there is room. A sensor behind the camera, or one too many for the column, gets `null`.
 */
export function placeSensors(
  spots: readonly (Spot | null)[],
  area: Area,
  around: readonly (Spot | null)[] = [],
): (PlacedSensor | null)[] {
  const { width, height } = SENSOR_SIZE
  const placed = spots.map((): PlacedSensor | null => null)
  const seen = spots.flatMap((spot, index) => (spot ? [{ spot, index }] : []))
  if (seen.length === 0) return placed

  const across = seen.map(({ spot }) => spot.x)
  const edges = around.flatMap((spot) => (spot ? [spot.x] : []))
  const middle = across.reduce((sum, x) => sum + x, 0) / across.length
  const [first, last] = [area.left + EDGE, area.right - EDGE - width]
  const left = clamp(
    Math.min(Math.min(...across) - AWAY, Math.min(...edges) - GAP) - width,
    first,
    Math.max(first, Math.min(middle - AWAY - width, last - width - GAP)),
  )
  const right = Math.max(
    left + width + GAP,
    clamp(
      Math.max(Math.max(...across) + AWAY, Math.max(...edges) + GAP),
      Math.min(last, middle + AWAY),
      last,
    ),
  )

  const sorted = seen.toSorted((a, b) => a.spot.x - b.spot.x)
  const half = Math.ceil(sorted.length / 2)
  const [top, bottom] = [area.top + EDGE, area.bottom - EDGE]
  for (const [side, column] of [
    ['left', sorted.slice(0, half)],
    ['right', sorted.slice(half)],
  ] as const) {
    const row = clamp((bottom - top) / Math.max(1, column.length), height + GAP, ROW)
    const all = column.length * row
    const center = column.reduce((sum, { spot }) => sum + spot.y, 0) / column.length
    const start = clamp(center - all / 2, top, Math.max(top, bottom - all))
    column
      .toSorted((a, b) => a.spot.y - b.spot.y)
      .forEach(({ spot, index }, i) => {
        const at = start + i * row
        if (at + height > bottom + EDGE) return
        placed[index] = { left: side === 'left' ? left : right, top: at, width, height, side, spot }
      })
  }
  return placed
}

/** Something with a tag, and where that is in the building. */
export interface Tagged extends Selection {
  readonly at: Vector3
  /** The other end of the room. A tag that is wider than the room leaves out the name. */
  readonly end?: Vector3
}

/** What the labels need to know, asked for in each frame. */
export interface Labelled {
  building(): Building | undefined
  system(): SystemId
  selected(): Selection | null
  hovered(): Selection | null
  /** Where the tags of the rooms and the equipment in the picture are. */
  tagged(): readonly Tagged[]
  /** The sensors of a piece of equipment. */
  sensors(equipment: string): readonly SensorPlace[]
  /** The corners of equipment whose labels stand beside all of it. It is empty for others. */
  corners(equipment: string): readonly Vector3[]
  /** What the panels leave free. */
  area(): Area
  /** Where something else is written in the picture. No tag is put there. */
  covered(): readonly Box[]
  choose(selection: Selection): void
}

interface TagElement {
  readonly button: HTMLButtonElement
  readonly name: HTMLElement
  readonly value: HTMLElement
  /** Has the colour of the temperature of a room. */
  readonly colour: HTMLElement | null
  /** Measured again when the text changes: with the name, and without it. */
  width: number
  shortWidth: number
}

interface SensorElement {
  readonly item: HTMLElement
  readonly name: HTMLElement
  readonly value: HTMLElement
  readonly line: SVGPathElement
  readonly dot: SVGCircleElement
  /** Where it is now, on its way to where it belongs. */
  shown: { left: number; top: number } | null
}

const keyOf = ({ kind, id }: Selection) => `${kind} ${id}`

/** The names of rooms and equipment, and the measured values of open equipment, in the picture. */
export class Labels {
  readonly element: HTMLElement
  private readonly rooms = html('div', { id: 'room-labels' })
  private readonly equipment = html('div', { id: 'equipment-labels' })
  private readonly sensors = html('ul', { id: 'sensor-labels' })
  private readonly lines = svg('svg', { 'aria-hidden': 'true' })
  private readonly tagElements = new Map<string, TagElement>()
  private readonly sensorElements = new Map<string, SensorElement>()
  private readonly motion = matchMedia('(prefers-reduced-motion: reduce)')
  private opened: string | null = null
  private sinceText = Infinity
  private tags: Tag[] = []

  constructor(
    private readonly camera: PerspectiveCamera,
    private readonly labelled: Labelled,
  ) {
    this.element = html(
      'div',
      { id: 'labels' },
      this.lines,
      this.rooms,
      this.equipment,
      this.sensors,
    )
  }

  /** Puts all labels where the camera sees what they belong to. Call it before each frame. */
  tick(seconds: number): void {
    const building = this.labelled.building()
    if (!building) return
    this.sinceText += seconds
    const isTextDue = this.sinceText > READABLE
    if (isTextDue) this.sinceText = 0

    const { width, height } = this.element.getBoundingClientRect()
    const size = { width, height }
    const taken = this.showSensors(building, size, isTextDue, seconds)
    this.showTags(building, size, isTextDue, [...taken, ...this.labelled.covered()])
  }

  private showSensors(building: Building, size: Size, isTextDue: boolean, seconds: number): Box[] {
    const selected = this.labelled.selected()
    const id = selected?.kind === 'equipment' ? selected.id : null
    const isNew = id !== this.opened
    if (isNew) this.open(building, id)
    if (id === null) return []

    if (isNew || isTextDue) {
      for (const label of sensorLabels(building, id)) {
        const element = this.sensorElements.get(label.id)
        if (!element) continue
        setText(element.name, label.name)
        setText(element.value, label.value)
      }
    }

    const sensors = this.labelled.sensors(id)
    const withLabel = new Set(sensors.map((it) => it.id))
    // A machine with many has no label for each of them, and a tour has the values in its text.
    if (sensors.length < this.sensorElements.size) {
      for (const [sensor, element] of this.sensorElements) {
        if (withLabel.has(sensor)) continue
        for (const part of [element.item, element.line, element.dot])
          part.toggleAttribute('hidden', true)
        element.shown = null
      }
    }
    if (sensors.length === 0) return []
    const places = placeSensors(
      sensors.map(({ at }) => spotOf(at, this.camera, size)),
      this.labelled.area(),
      this.labelled.corners(id).map((at) => spotOf(at, this.camera, size)),
    )
    // They glide when two of them change places.
    const share = this.motion.matches ? 1 : 1 - Math.exp(-seconds * 13)
    const taken: Box[] = []
    sensors.forEach((sensor, i) => {
      const [element, place] = [this.sensorElements.get(sensor.id), places[i]]
      if (!element) return
      for (const part of [element.item, element.line, element.dot]) {
        part.toggleAttribute('hidden', !place)
      }
      if (!place) {
        element.shown = null
        return
      }
      const from = element.shown ?? place
      const left = from.left + (place.left - from.left) * share
      const top = from.top + (place.top - from.top) * share
      element.shown = { left, top }
      taken.push({ ...place, left, top })
      moveTo(element.item, left, top)

      const isLeft = place.side === 'left'
      const [x, y] = [isLeft ? left + place.width : left, top + place.height / 2]
      const { spot } = place
      const [end, turn] = [`${spot.x.toFixed(1)} ${spot.y.toFixed(1)}`, x + (isLeft ? 18 : -18)]
      element.line.setAttribute('d', `M${x.toFixed(1)} ${y.toFixed(1)}H${turn.toFixed(1)}L${end}`)
      element.dot.setAttribute('cx', spot.x.toFixed(1))
      element.dot.setAttribute('cy', spot.y.toFixed(1))
    })
    return taken
  }

  /** Makes the labels for the sensors of another piece of equipment. */
  private open(building: Building, id: string | null): void {
    this.opened = id
    this.sensorElements.clear()
    const labels = id === null ? [] : sensorLabels(building, id)
    for (const label of labels) {
      const [name, value] = [html('span'), html('b')]
      this.sensorElements.set(label.id, {
        // The space keeps the two apart for those who listen.
        item: html('li', {}, name, ' ', value),
        name,
        value,
        line: svg('path'),
        dot: svg('circle', { r: '3.5' }),
        shown: null,
      })
    }
    const elements = [...this.sensorElements.values()]
    const name = building.model.equipment.find((it) => it.id === id)?.name ?? ''
    this.sensors.setAttribute('aria-label', `Sensors of ${name}`)
    this.sensors.hidden = elements.length === 0
    this.sensors.replaceChildren(...elements.map(({ item }) => item))
    this.lines.replaceChildren(...elements.map(({ line }) => line), ...elements.map((it) => it.dot))
  }

  private showTags(building: Building, size: Size, isTextDue: boolean, taken: Box[]): void {
    const { labelled } = this
    const before = this.tags.map(keyOf).join()
    const places = new Map(labelled.tagged().map((it) => [keyOf(it), it]))
    this.tags = tagsOf(building, labelled.system(), labelled.selected(), labelled.hovered()).filter(
      (tag) => places.has(keyOf(tag)),
    )
    const isNew = this.tags.map(keyOf).join() !== before
    if (isNew) this.keepOnly(this.tags)

    const shown = this.tags.flatMap((tag) => {
      const [element, place] = [this.tagElement(tag), places.get(keyOf(tag))]
      if (isNew || isTextDue) {
        write(element, tag)
        const celsius = element.colour ? roomTemperature(building, tag.id) : undefined
        if (element.colour && celsius !== undefined) {
          element.colour.style.background = cssColour('room', celsius)
        }
      }
      if (!place) return []
      const isShort = tag.value !== '' && this.isNarrow(place, element.width, size)
      element.button.classList.toggle('short', isShort)
      const width = isShort ? element.shortWidth : element.width
      return [{ element, kind: tag.kind, at: place.at, width }]
    })
    placeTags(shown, this.camera, size, labelled.area(), taken).forEach((box, i) => {
      const button = shown[i]?.element.button
      if (!button) return
      button.classList.toggle('no-room', !box)
      if (box) moveTo(button, box.left, box.top)
    })
  }

  private isNarrow({ at, end }: Tagged, width: number, size: Size): boolean {
    if (!end) return false
    const [from, to] = [spotOf(at, this.camera, size), spotOf(end, this.camera, size)]
    return from !== null && to !== null && Math.hypot(to.x - from.x, to.y - from.y) < width
  }

  private tagElement(tag: Tag): TagElement {
    const known = this.tagElements.get(keyOf(tag))
    if (known) return known
    const [name, value] = [html('span'), html('b')]
    // Not reached with Tab, because the list beside the picture has the same choices.
    const colour = tag.kind === 'room' ? html('i', { 'aria-hidden': 'true' }) : null
    const inside = [...(colour ? [colour] : []), name, ' ', value]
    const button = html('button', { type: 'button', tabindex: '-1' }, ...inside)
    button.addEventListener('click', () => {
      this.labelled.choose({ kind: tag.kind, id: tag.id })
    })
    const element = { button, name, value, colour, width: 0, shortWidth: 0 }
    this.tagElements.set(keyOf(tag), element)
    const group = tag.kind === 'room' ? this.rooms : this.equipment
    group.append(button)
    return element
  }

  private keepOnly(tags: readonly Tag[]): void {
    const kept = new Set(tags.map(keyOf))
    for (const [key, { button }] of this.tagElements) {
      if (kept.has(key)) continue
      button.remove()
      this.tagElements.delete(key)
    }
  }
}

function write(element: TagElement, tag: Tag): void {
  const { button, name, value } = element
  const isSame = name.textContent === tag.name && value.textContent === tag.value
  if (isSame && element.width > 0) return
  setText(name, tag.name)
  setText(value, tag.value)
  button.classList.add('short')
  element.shortWidth = button.offsetWidth
  button.classList.remove('short')
  element.width = button.offsetWidth
}

function moveTo(element: HTMLElement, left: number, top: number): void {
  element.style.transform = `translate(${left.toFixed(1)}px, ${top.toFixed(1)}px)`
}

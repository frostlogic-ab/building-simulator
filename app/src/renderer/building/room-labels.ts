import { type PerspectiveCamera, Vector3 } from 'three/webgpu'
import type { Building } from '../state/building'
import type { Point } from '../scene/geometry'
import { roomTemperature } from './conditions'
import { type Plan, toStage } from './plan'
import './room-labels.css'

/** With one decimal and a real minus sign, and never "−0.0". */
export function formatCelsius(celsius: number): string {
  const text = celsius.toFixed(1)
  return `${Number(text) === 0 ? text.replace('-', '') : text.replace('-', '−')} °C`
}

interface Label {
  room: string
  element: HTMLElement
  value: HTMLElement
  at: Vector3
}

/** The name and the temperature of each room, at its lower left corner in the picture. */
export class RoomLabels {
  readonly element = document.createElement('div')
  private labels: Label[] = []
  private readonly place = new Vector3()

  constructor() {
    this.element.id = 'room-labels'
  }

  show(plan: Plan): void {
    this.labels = plan.rooms.map(({ id, name, inside, walls }) => {
      const element = document.createElement('p')
      const title = document.createElement('span')
      title.textContent = name
      const value = document.createElement('b')
      element.append(title, value)
      const corner: Point = [
        inside.from[0] + 0.15,
        inside.from[1] + 0.1,
        inside.to[2] + (walls.front?.thickness ?? 0),
      ]
      return { room: id, element, value, at: new Vector3(...toStage(corner, plan.turns)) }
    })
    this.element.replaceChildren(...this.labels.map(({ element }) => element))
  }

  update(building: Building): void {
    for (const { room, value } of this.labels) {
      const celsius = roomTemperature(building, room)
      const text = celsius === undefined ? '' : formatCelsius(celsius)
      if (value.textContent !== text) value.textContent = text
    }
  }

  /** Puts the labels where the camera sees their rooms. */
  follow(camera: PerspectiveCamera): void {
    const { clientWidth, clientHeight } = this.element
    for (const { element, at } of this.labels) {
      const { x, y, z } = this.place.copy(at).project(camera)
      element.hidden = z > 1
      const [left, top] = [((x + 1) / 2) * clientWidth, ((1 - y) / 2) * clientHeight]
      element.style.transform = `translate(${left.toFixed(1)}px, ${top.toFixed(1)}px)`
    }
  }
}

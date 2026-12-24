import { type PerspectiveCamera, Vector3 } from 'three/webgpu'
import type { Building } from '../state/building'
import type { Point } from '../scene/geometry'
import { cssColour } from '../flows/scales'
import { formatTemperature } from '../ui/format'
import { roomTemperature } from './conditions'
import { type Plan, toStage } from './plan'
import './room-labels.css'

interface Label {
  room: string
  element: HTMLElement
  value: HTMLElement
  /** Has the colour of the temperature. */
  colour: HTMLElement
  at: Vector3
}

/** The name, the temperature and its colour for each room, at its lower left corner in the picture. */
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
      const colour = document.createElement('i')
      element.append(colour, title, value)
      const corner: Point = [
        inside.from[0] + 0.15,
        inside.from[1] + 0.1,
        inside.to[2] + (walls.front?.thickness ?? 0),
      ]
      return { room: id, element, value, colour, at: new Vector3(...toStage(corner, plan.turns)) }
    })
    this.element.replaceChildren(...this.labels.map(({ element }) => element))
  }

  update(building: Building): void {
    for (const { room, value, colour } of this.labels) {
      const celsius = roomTemperature(building, room)
      const text = celsius === undefined ? '' : formatTemperature(celsius)
      if (value.textContent === text) continue
      value.textContent = text
      colour.style.background = celsius === undefined ? '' : cssColour('room', celsius)
    }
  }

  /** Makes the labels larger while the temperatures are what the user looks at. */
  setColoured(isColoured: boolean): void {
    this.element.classList.toggle('coloured', isColoured)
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

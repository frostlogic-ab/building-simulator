import type { PointId } from '../../../shared/bms-api'
import { cssColour } from '../../flows/scales'
import { html, setText } from '../dom'
import { formatNumber } from '../format'
import { createSlider } from './controls'
import type { Known } from './feed'
import type { Context, Screen } from './screen'
import { differenceOf, findPoint, formatValue, nameOf, wanted } from './words'

/** How far a person can move the setpoints of all rooms, and in which steps, in °C. */
const FARTHEST = 5
const STEP = 0.5

interface Tile {
  readonly name: string
  readonly temperature: PointId
  /** Left out when the BMS does not decide it. */
  readonly setpoint?: PointId
}

/** The rooms that the BMS holds, or else every device that measures a room. */
function tilesOf({ project, control }: Known): Tile[] {
  if (control?.rooms) return control.rooms.rooms
  return project.devices.flatMap(({ id: device, points }) => {
    const temperature = `${device}/room-temperature`
    return points.some(({ id }) => id === temperature)
      ? [{ name: nameOf(device), temperature }]
      : []
  })
}

/** A tile for each room, and how to move the setpoints of all of them. */
export function createRooms({ feed, send }: Context, first: Known): Screen {
  const { project } = first
  const tiles = tilesOf(first).map((room) => {
    const colour = html('i', { class: 'room-colour', 'aria-hidden': 'true' })
    const value = html('span')
    const note = html('small')
    const name = html('span', {}, room.name)
    if (room.setpoint) name.append(note)
    const element = html('li', {}, name, html('b', {}, colour, value))
    return { room, colour, value, note, element }
  })
  const element = html('div')
  if (tiles.length > 0) {
    const list = html('ul', { class: 'room-tiles' }, ...tiles.map((tile) => tile.element))
    element.append(html('h3', {}, 'Rooms'), list)
  }
  const slider = createSlider(
    'Move every room setpoint',
    { min: -FARTHEST, max: FARTHEST, step: STEP },
    (value) => `${formatNumber(value, 1)} °C`,
    (value) => send({ type: 'shift-rooms', shift_k: value }, 'The setpoint of the rooms'),
  )
  if (first.control?.rooms) element.append(slider.element)

  return {
    element,
    update: ({ points, control }) => {
      for (const { room, colour, value, note } of tiles) {
        const state = points[room.temperature]
        const now = state?.value
        setText(value, formatValue(now, findPoint(project, room.temperature)?.range))
        colour.hidden = typeof now !== 'number'
        if (typeof now === 'number') colour.style.background = cssColour('room', now)
        if (!room.setpoint) continue
        const asked = points[room.setpoint]
        const range = findPoint(project, room.setpoint)?.range
        const setpoint = `Set to ${formatValue(wanted(asked), range)}`
        const isSilent = state?.contact === 'silent'
        setText(note, isSilent ? 'No contact' : differenceOf(asked, range) || setpoint)
      }
      slider.show(control?.rooms?.shift_k, feed.status === 'running')
    },
  }
}

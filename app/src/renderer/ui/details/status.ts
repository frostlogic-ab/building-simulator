import type { ActivityEntry, PointId } from '../../../shared/api'
import { litresIn, tapsOf, tapWaterOf } from '../../equipment/tap-water'
import { waitsFor } from '../../equipment/type'
import type { Building } from '../../state/building'
import { type Point, pointsOf } from './points'

/** One word on how the equipment is, with the colour of its mark. */
export interface Status {
  readonly light: 'good' | 'warn' | 'bad' | 'idle'
  readonly text: string
}

export const NOT_CONNECTED: Status = { light: 'warn', text: 'Not connected' }

/** The switches that turn a whole piece of equipment on and off, by the name of the point. */
const SWITCHES = ['auto', 'on']

/** How a piece of equipment is, from its points and from who switched it off. */
export function statusOf(building: Building, equipment: string): Status {
  // It does nothing then, whatever its points say.
  if (waitsFor(building.model, equipment).length > 0) return NOT_CONNECTED
  const points = pointsOf(building, equipment)
  const isShut = tapWaterOf(building.model).supplyValves.some(
    (valve) =>
      valve.equipment === equipment && building.points.get(valve.point)?.true_value === false,
  )
  if (isShut) return { light: 'warn', text: 'Water supply shut' }
  const taps = tapsOf(building.model, equipment)
  if (taps.length > 0) {
    return litresIn(building.flows, taps) > 0
      ? { light: 'good', text: 'In use' }
      : { light: 'idle', text: 'Not in use' }
  }
  const isOn = (name: string): boolean | undefined => {
    const point = points.find((it) => it.name === name && !it.range)
    const value = point && (point.values.measured ?? point.values.true_value)
    return typeof value === 'boolean' ? value : undefined
  }
  const decidedBy = (decider: string) => points.some(({ values }) => values.decider === decider)

  // Its own protection wins over everything else, also over a switch.
  if (isOn('frost-alarm')) return { light: 'bad', text: 'Frost protection' }
  if (decidedBy('protection')) return { light: 'bad', text: 'Held by its protection' }

  const onOff = points.find(isSwitch)
  if (onOff?.values.commanded === false) {
    return isOffBySchedule(building.activity, onOff.id)
      ? { light: 'idle', text: 'Off by schedule' }
      : { light: 'warn', text: 'Off' }
  }
  const program = building.programs.find((it) => it.equipment === equipment)
  if (program?.state === 'gone' || program?.state === 'not-answering') {
    return { light: 'bad', text: 'Program stopped' }
  }
  if (program?.state === 'waiting-for-answer') {
    return { light: 'idle', text: 'Waiting for your program' }
  }
  if (program?.state === 'needs-permission' || program?.state === 'waiting-to-connect') {
    return { light: 'idle', text: 'No program yet' }
  }
  const running = isOn('running') ?? (onOff ? true : undefined)
  if (running !== undefined) {
    if (!running) return { light: 'idle', text: 'Not running' }
    return { light: 'good', text: decidedBy('hand') ? 'Running, by hand' : 'Running' }
  }
  const open = isOn('open')
  if (open !== undefined) {
    return open ? { light: 'good', text: 'Open' } : { light: 'warn', text: 'Shut' }
  }
  return { light: 'good', text: decidedBy('hand') ? 'In operation, by hand' : 'In operation' }
}

export const isSwitch = ({ kind, name, range }: Point): boolean =>
  kind === 'setpoint' && !range && SWITCHES.includes(name)

/** Whether the BMS was the last one to write Off. Anyone else does it on purpose. */
function isOffBySchedule(activity: readonly ActivityEntry[], point: PointId): boolean {
  const last = activity.findLast(
    (it) =>
      (it.change === 'write' || it.change === 'release') && it.point === point && it.new === false,
  )
  return last?.who === 'BMS'
}

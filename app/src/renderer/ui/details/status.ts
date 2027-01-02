import type { ActivityEntry, PointId } from '../../../shared/api'
import { breakersIn, breakerState } from '../../equipment/electricity'
import { litresIn, tapsOf, tapWaterOf } from '../../equipment/tap-water'
import { isCo2Plant, isGasCooler, typeOf, waitsFor } from '../../equipment/type'
import type { Building } from '../../state/building'
import { cabinetStatus } from './cabinets'
import { type Point, pointsOf } from './points'

/** One word on how the equipment is, with the colour of its mark. */
export interface Status {
  readonly light: 'good' | 'warn' | 'bad' | 'idle'
  readonly text: string
}

export const NOT_CONNECTED: Status = { light: 'warn', text: 'Not connected' }
export const NO_POWER: Status = { light: 'bad', text: 'No power' }

/** The switches that turn a whole piece of equipment on and off, by the name of the point. */
const SWITCHES = ['auto', 'on']

/** How a piece of equipment is, from its points and from who switched it off. */
export function statusOf(building: Building, equipment: string): Status {
  // It does nothing then, whatever its points say.
  if (waitsFor(building.model, equipment).length > 0) return NOT_CONNECTED
  const broken = breakersOf(building, equipment)
  if (broken) return broken
  if (building.withoutPower.has(equipment)) return NO_POWER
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
  const type = typeOf(building.model, equipment)
  if (type && isCo2Plant(type)) {
    // To keep a compressor from starting too often is a part of the usual work of a rack.
    const hasAlarm = points.some(
      ({ kind, name }) => kind === 'status' && name.endsWith('-alarm') && isOn(name),
    )
    if (hasAlarm) return { light: 'bad', text: 'Alarm of its protection' }
  } else if (decidedBy('protection')) return { light: 'bad', text: 'Held by its protection' }

  const cold = cabinetStatus(building, equipment)
  if (cold?.light === 'bad') return cold
  const onOff = points.find(isSwitch)
  if (onOff?.values.commanded === false) {
    return isOffBySchedule(building.activity, onOff.id)
      ? { light: 'idle', text: 'Off by schedule' }
      : { light: 'warn', text: 'Off' }
  }
  if (type && isGasCooler(type) && !decidedBy('hand')) {
    const fans = points.find((it) => it.kind === 'actuator')?.values.true_value
    return typeof fans === 'number' && fans >= 1
      ? { light: 'good', text: 'Running' }
      : { light: 'idle', text: 'Resting' }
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
  if (cold) return cold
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

/** What a breaker that is not closed says about its board. Nothing when all of them are. */
function breakersOf(building: Building, equipment: string): Status | undefined {
  const { model, points, tripped, withoutPower } = building
  const type = typeOf(model, equipment)
  if (!type) return undefined
  const breakers = breakersIn(type, equipment).map(({ point, isMain }) => {
    const isOn = points.get(point)?.true_value !== false
    return { isMain, state: breakerState(isOn, tripped.has(point)) }
  })
  const main = breakers.find(({ isMain, state }) => isMain && state !== 'closed')
  if (main) {
    return main.state === 'tripped'
      ? { light: 'bad', text: 'Main breaker tripped' }
      : { light: 'warn', text: 'Main breaker open' }
  }
  // Without power, that says more than a breaker for a part of it.
  if (withoutPower.has(equipment)) return undefined
  const count = (state: string) => breakers.filter((it) => it.state === state).length
  const [trips, open] = [count('tripped'), count('open')]
  if (trips > 0) {
    return {
      light: 'bad',
      text: trips === 1 ? 'A breaker tripped' : `${String(trips)} breakers tripped`,
    }
  }
  if (open > 0) {
    return {
      light: 'warn',
      text: open === 1 ? 'A breaker is open' : `${String(open)} breakers are open`,
    }
  }
  return undefined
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

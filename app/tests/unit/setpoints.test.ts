import { describe, expect, it } from 'vitest'
import { TYPES } from '../../src/renderer/equipment/type'
import { firstMoment, type Building, type StateMessage } from '../../src/renderer/state/building'
import { roomInWords } from '../../src/renderer/ui/details/building'
import { equipmentControls, roomControls } from '../../src/renderer/ui/details/controls'
import { equipmentInWords, headline } from '../../src/renderer/ui/details/equipment'
import { pointsOf, setpointsBySensor } from '../../src/renderer/ui/details/points'
import { roomTrend, trendOf } from '../../src/renderer/ui/details/trends'
import type { Model, PointInfo, PointValues, Range } from '../../src/shared/api'
import { readRecording } from '../fixtures/recording'

const messages = readRecording().flatMap(({ received }) => (received ? [received] : []))
const model = messages.find((it) => it.type === 'model')
const first = messages.find((it) => it.type === 'state')
if (!model || !first) throw new Error('The recording has no building')

type Kind = 'switch' | { number: Range }
interface Points {
  sensors: { id: string; range: Range }[]
  points: Partial<Record<string, { id: string; kind?: Kind }>>[]
}

/**
 * All points of a type, as the core tells the app: by their names, and with every sensor, also what no
 * network can see.
 */
function pointsOfType(type: string, id: string): PointInfo[] {
  const { sensors, points } = TYPES[type] as unknown as Points
  const measured = sensors.map(({ id: sensor, range: { unit, min, max } }): PointInfo => ({
    id: `${id}/${sensor}`,
    kind: 'sensor',
    writable: false,
    range: { unit, min, max },
  }))
  const others = points.flatMap(({ setpoint, status }): PointInfo[] => {
    const point = setpoint ?? status
    if (!point) return []
    const range = typeof point.kind === 'object' ? point.kind.number : undefined
    const kind = setpoint ? 'setpoint' : 'status'
    return [
      { id: `${id}/${point.id}`, kind, writable: kind === 'setpoint', ...(range && { range }) },
    ]
  })
  return [...measured, ...others].sort((a, b) => (a.id < b.id ? -1 : 1))
}

/** The recorded room with one piece of equipment, which has the points of its type today. */
function roomWith(type: string, id: string, values: Record<string, PointValues>): Building {
  const place = { position: { x_m: 1, y_m: 1, z_m: 1 }, rotation_deg: 0, room: 'room-1' }
  const points = pointsOfType(type, id)
  const changes = { equipment: [{ id, name: 'Device', type, ...place }], points }
  return firstMoment(
    { ...model, ...changes } as Model,
    { ...first, points: { ...first?.points, ...values } } as StateMessage,
  )
}

const pairsOf = (type: string) =>
  [...setpointsBySensor(pointsOf(roomWith(type, 'it', {}), 'it'))].map(([sensor, { name }]) => [
    sensor.slice('it/'.length),
    name,
  ])

describe('a setpoint and its sensor', () => {
  it('belong together as the controller has them, whatever else is measured in °C', () => {
    expect(pairsOf('room-unit')).toEqual([['room-temperature', 'setpoint']])
    expect(pairsOf('room-cooler')).toEqual([['air-in', 'air-setpoint']])
    expect(pairsOf('chilled-cabinet')).toEqual([['air', 'air-setpoint']])
    expect(pairsOf('ceiling-cooler')).toEqual([['air', 'air-setpoint']])
    expect(pairsOf('chiller')).toEqual([['cold-water-out', 'cold-water-setpoint']])
    expect(pairsOf('ahu')).toContainEqual(['supply-air', 'supply-air-setpoint'])
    expect(pairsOf('electric-heater')).toEqual([['room-temperature', 'setpoint']])
  })
})

describe('a room unit as it is today', () => {
  const now = roomWith('room-unit', 'room-unit-1', {
    'room-unit-1/room-temperature': { true_value: 20.9, measured: 21 },
    'room-unit-1/cold-surface': { true_value: 16, measured: 16 },
    'room-unit-1/co2': { true_value: 600, measured: 620 },
    'room-unit-1/setpoint': { commanded: 21.5 },
    'room-unit-1/cooling-setpoint': { commanded: 23 },
  })

  it('has a slider for its setpoint, in its own panel and in that of the room', () => {
    for (const controls of [
      equipmentControls(now, 'room-unit-1'),
      roomControls(now, 'room-1').filter(({ name }) => name !== 'People'),
    ]) {
      expect(controls.map(({ id, name }) => [id, name])).toEqual([
        ['room-unit-1/setpoint', 'Setpoint'],
      ])
    }
  })

  it('gives the room its setpoint in the chart and in the values', () => {
    const lines = [{ point: 'room-unit-1/room-temperature' }, { point: 'room-unit-1/setpoint' }]
    expect(roomTrend(now, 'room-1')).toMatchObject({ lines })
    expect(trendOf(now, 'room-unit-1')).toMatchObject({ lines })
    const setpoint = { name: 'Setpoint', value: '21.5 °C' }
    expect(roomInWords(now, 'room-1')?.values).toContainEqual(setpoint)
    expect(headline(now, 'room-unit-1')).toBe('21.0 °C')
  })

  it('shows every other point once', () => {
    const words = equipmentInWords(now, 'room-unit-1')
    const shown = [...(words?.rows ?? []), ...(words?.facts ?? [])].map(({ id }) => id)
    const points = now.model.points.map(({ id }) => id)
    expect(shown.toSorted()).toEqual(
      points.filter((it) => it !== 'room-unit-1/setpoint').toSorted(),
    )
  })
})

describe('a room cooler', () => {
  it('has a slider and a line in its chart for the temperature that it holds', () => {
    const now = roomWith('room-cooler', 'room-cooler-1', {
      'room-cooler-1/air-in': { true_value: 22, measured: 22.1 },
      'room-cooler-1/air-setpoint': { commanded: 22 },
    })
    const setpoint = equipmentControls(now, 'room-cooler-1').find(
      ({ id }) => id === 'room-cooler-1/air-setpoint',
    )
    expect(setpoint).toMatchObject({ kind: 'slider', value: 22, min: 15, max: 35 })
    expect(trendOf(now, 'room-cooler-1')).toMatchObject({
      lines: [{ point: 'room-cooler-1/air-in' }, { point: 'room-cooler-1/air-setpoint' }],
    })
  })
})

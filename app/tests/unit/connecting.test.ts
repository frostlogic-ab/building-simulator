import { describe, expect, it } from 'vitest'
import equipmentFile from '../../../buildings/one-room/equipment.json'
import roomsFile from '../../../buildings/one-room/rooms.json'
import { LIBRARY } from '../../src/renderer/equipment/library'
import { choicesFor } from '../../src/renderer/ui/details/connection-choices'
import { sizeFields } from '../../src/renderer/ui/details/replace-form'
import type { Equipment, PortPoints, Room } from '../../src/shared/api'

const model = {
  equipment: equipmentFile.equipment as unknown as Equipment[],
  rooms: roomsFile.rooms as unknown as Room[],
}

describe('the choices for a port', () => {
  const supply: PortPoints = {
    port: 'heating-supply',
    medium: 'water',
    direction: 'in',
    required: true,
    connected_to: [],
    points: [
      { at: { id: 'shut-off-valve-1', port: 'outlet' }, length_m: 8.44, is_at_work: true },
      { at: { id: 'heat-source-1', port: 'supply' }, length_m: 9, is_at_work: true },
    ],
  }

  it('has the nearest place suggested, and the others to choose from', () => {
    const [port] = choicesFor(model, [supply])
    expect(port).toEqual({
      id: 'heating-supply',
      name: 'Heating supply',
      choices: [
        { key: 'shut-off-valve-1/outlet', text: 'Heating shut-off valve (outlet), 8.4 m' },
        { key: 'heat-source-1/supply', text: 'Heating water (supply), 9.0 m' },
      ],
      now: '',
      suggested: 'shut-off-valve-1/outlet',
    })
  })

  it('shows what is connected, and says when there is nothing to connect to', () => {
    const now = { id: 'ahu-1', port: 'heating-return' }
    const [connected, none, spare] = choicesFor(model, [
      { ...supply, connected_to: [now] },
      { ...supply, points: [] },
      { ...supply, required: false },
    ])
    expect(connected?.suggested).toBe('ahu-1/heating-return')
    expect(connected?.choices).toHaveLength(3)
    expect(none?.choices).toEqual([{ key: '', text: 'Nothing suitable in this building' }])
    expect(spare?.suggested).toBe('')
  })
})

describe('a place that is not connected itself', () => {
  it('says so in the choices', () => {
    const at = { id: 'shut-off-valve-1', port: 'outlet' }
    const [port] = choicesFor(model, [
      {
        port: 'heating-supply',
        medium: 'water',
        direction: 'in',
        required: true,
        connected_to: [],
        points: [{ at, length_m: 2, is_at_work: false }],
      },
    ])
    expect(port?.choices[0]?.text).toBe(
      'Heating shut-off valve (outlet), 2.0 m, not connected itself',
    )
  })
})

describe('replacing equipment', () => {
  it('begins at the sizes that it has, or at those of another type', () => {
    const radiator = LIBRARY.find(({ id }) => id === 'radiator')
    if (!radiator) throw new Error('The radiator is missing')
    const sizes = { power: { value: 0.7, unit: 'kW' } }
    const valuesOf = (type: string) =>
      sizeFields(radiator, { type, sizes }).map(({ id, value }) => [id, value])
    expect(valuesOf('radiator')).toEqual([
      ['power', 0.7],
      ['valve-kvs', 0.63],
    ])
    expect(valuesOf('electric-heater')).toEqual([
      ['power', 1.5],
      ['valve-kvs', 0.63],
    ])
  })
})

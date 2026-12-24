import { Box3, Ray, Vector3 } from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import { bracketsOf, pick, type Target } from '../../src/renderer/scene/pick'

const box = (from: [number, number, number], to: [number, number, number]) =>
  new Box3(new Vector3(...from), new Vector3(...to))

/** A room with a sensor on its back wall, and a unit on the roof. */
const TARGETS: Target[] = [
  { kind: 'room', id: 'office', name: 'Office', box: box([0, 0, -8], [12, 3, 0]) },
  { kind: 'equipment', id: 'unit', name: 'Unit', box: box([4, 3.3, -6], [7, 4.5, -5]) },
  {
    kind: 'equipment',
    id: 'sensor',
    name: 'Sensor',
    box: box([6, 1.5, -8], [6.08, 1.62, -7.98]),
    room: 'office',
  },
]

/** What is met from `from` on the way to `to`. */
const picked = (
  from: [number, number, number],
  to: [number, number, number],
  onlyEquipment = false,
) => {
  const start = new Vector3(...from)
  const direction = new Vector3(...to).sub(start).normalize()
  return pick(new Ray(start, direction), TARGETS, onlyEquipment)?.id
}

describe('what is under the pointer', () => {
  it('is the room, the equipment in it, or the equipment on its roof', () => {
    expect(picked([6, 2, 20], [2, 1, -4])).toBe('office')
    expect(picked([6, 2, 20], [6.04, 1.56, -8])).toBe('sensor')
    expect(picked([6, 5, 20], [5, 4, -5])).toBe('unit')
  })

  it('is nothing beside the building', () => {
    expect(picked([6, 2, 20], [30, 2, 0])).toBeUndefined()
    expect(picked([6, 2, 20], [6, 40, 0])).toBeUndefined()
  })

  it('is also something small when the pointer is just beside it', () => {
    expect(picked([6, 2, 20], [6.14, 1.56, -8])).toBe('sensor')
    expect(picked([6, 2, 20], [6.5, 1.56, -8])).toBe('office')
  })

  it('is not what the ceiling hides', () => {
    // Up through the open side of the room, to the unit on its roof
    expect(picked([5, 1, 3], [5, 3.6, -5.5])).toBe('office')
  })

  it('is only equipment while everything else is glass', () => {
    expect(picked([5, 1, 3], [5, 3.6, -5.5], true)).toBe('unit')
    expect(picked([6, 2, 20], [2, 1, -4], true)).toBeUndefined()
  })
})

it('draws a bracket at each corner of a box, along its edges', () => {
  const lines = bracketsOf(box([0, 0, 0], [3, 1, 1]))
  expect(lines).toHaveLength(24)
  const all = new Box3().setFromPoints(lines.flat())
  expect(all).toEqual(box([0, 0, 0], [3, 1, 1]))
  const lengths = new Set(lines.map(([corner, end]) => corner.distanceTo(end).toFixed(2)))
  // At most 0.4 m, and never so long that two of them meet
  expect(lengths).toEqual(new Set(['0.40', '0.30']))
})

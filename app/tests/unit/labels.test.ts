import { Box3, MeshStandardNodeMaterial, PerspectiveCamera, Vector3 } from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import ahu from '../../../equipment/ahu/equipment.json'
import { Installation } from '../../src/renderer/equipment/installation'
import { spotOf } from '../../src/renderer/scene/camera'
import type { Materials } from '../../src/renderer/scene/materials'
import type { Building } from '../../src/renderer/state/building'
import { Store } from '../../src/renderer/state/store'
import {
  type Area,
  type Box,
  type PlacedTag,
  placeSensors,
  placeTags,
  sensorLabels,
  tagsOf,
} from '../../src/renderer/ui/labels'
import type { PointValues, ServerMessage } from '../../src/shared/api'
// As text, because the part of the page that is tested here has no Node to read files with.
import recording from '../fixtures/one-room.jsonl?raw'

const store = new Store()
for (const line of recording.trimEnd().split('\n')) {
  const { at, received } = JSON.parse(line) as { at: number; received?: ServerMessage }
  if (received) store.receive(received, at)
}
const recorded = store.building
if (!recorded) throw new Error('The recording has no building')
const building: Building = recorded

/** Stands in for the library, which needs a browser to load its images. */
const material = new MeshStandardNodeMaterial()
const installation = new Installation(new Proxy({} as Materials, { get: () => material }))
installation.build(building.model)

/** The building with other values of some points. */
const withPoints = (changes: Record<string, PointValues>): Building => ({
  ...building,
  points: new Map([...building.points, ...Object.entries(changes)]),
})

const SIZE = { width: 1280, height: 800 }
/** What the bars and the panel leave free. */
const AREA = { left: 212, right: 1040, top: 48, bottom: 720 }

function cameraAt(position: Vector3, target: Vector3): PerspectiveCamera {
  const camera = new PerspectiveCamera(30, SIZE.width / SIZE.height, 0.1, 900)
  camera.position.copy(position)
  camera.lookAt(target)
  camera.updateMatrixWorld()
  return camera
}

/** Cameras all around `target`, from close by to far away, and from below it to above it. */
function camerasAround(target: Vector3, distances: readonly number[]): PerspectiveCamera[] {
  return distances.flatMap((distance) =>
    [-0.1, 0.1, 0.5, 1.2].flatMap((up) =>
      Array.from({ length: 24 }, (_, i) => {
        const [angle, level] = [(i / 24) * 2 * Math.PI, Math.cos(up) * distance]
        const away = new Vector3(Math.sin(angle) * level, Math.sin(up) * distance, 0)
        return cameraAt(away.setZ(Math.cos(angle) * level).add(target), target)
      }),
    ),
  )
}

const overlap = (a: Box, b: Box) =>
  a.left < b.left + b.width &&
  b.left < a.left + a.width &&
  a.top < b.top + b.height &&
  b.top < a.top + a.height

const isIn = (area: Area, { left, top, width, height }: Box) =>
  left >= area.left && left + width <= area.right && top >= area.top && top + height <= area.bottom

function overlapping(boxes: readonly (Box | null)[]): [Box, Box][] {
  const shown = boxes.filter((box) => box !== null)
  return shown.flatMap((a, i) =>
    shown.slice(i + 1).flatMap((b): [Box, Box][] => (overlap(a, b) ? [[a, b]] : [])),
  )
}

describe('the name tags', () => {
  /** About as wide as the browser makes it. */
  const widthOf = (text: string) => 20 + text.length * 6.5
  const placeOf = (id: string): Vector3 => {
    const bounds = installation.get(id)?.bounds ?? new Box3()
    return bounds.getCenter(new Vector3()).setY(bounds.max.y + 0.15)
  }
  const real = ['air', 'heat', 'net'].flatMap((system) =>
    tagsOf(building, system as 'air', null, null).map(({ kind, id, name, value }): PlacedTag => {
      const at = kind === 'room' ? new Vector3(0.15, 0.1, 0) : placeOf(id)
      return { kind, at, width: widthOf(`${name} ${value}`) }
    }),
  )
  /** As close together as in a full plant room. */
  const crowded = Array.from({ length: 40 }, (_, i): PlacedTag => ({
    kind: i % 5 === 0 ? 'room' : 'equipment',
    at: new Vector3((i % 8) * 0.9, Math.floor(i / 8) * 0.4, (i % 3) * 1.5),
    width: 60 + (i % 7) * 20,
  }))

  it.each([
    ['the building', real, new Vector3(6, 3, -4), [3, 9, 25, 60]],
    ['a full plant room', crowded, new Vector3(3, 1, 1.5), [2, 6, 15, 60]],
  ])('never overlap in %s, wherever the camera is', (_, tags, middle, distances) => {
    let [shown, hidden] = [0, 0]
    for (const camera of camerasAround(middle, distances)) {
      const boxes = placeTags(tags, camera, SIZE, AREA)
      expect(overlapping(boxes)).toEqual([])
      // None is under the bars and the panels, not even a part of it.
      expect(boxes.filter((box) => box !== null && !isIn(AREA, box))).toEqual([])
      shown += boxes.filter((box) => box !== null).length
      hidden += boxes.filter((box) => box === null).length
    }
    // The cameras are such that some tags would have been on top of others.
    expect(shown).toBeGreaterThan(200)
    expect(hidden).toBeGreaterThan(200)
  })

  it('stay off what is there already', () => {
    const camera = cameraAt(new Vector3(6, 3, 20), new Vector3(6, 3, -4))
    const all = [{ left: 0, top: 0, ...SIZE }]
    expect(placeTags(real, camera, SIZE, AREA, all).every((box) => box === null)).toBe(true)
  })

  it('move in from the edge of the free area, and are not shown far outside it', () => {
    const camera = cameraAt(new Vector3(0, 0, 10), new Vector3(0, 0, 0))
    const tagAt = (x: number): PlacedTag => ({
      kind: 'equipment',
      at: new Vector3(x, 0, 0),
      width: 120,
    })
    const { x } = spotOf(new Vector3(0, 0, 0), camera, SIZE) ?? { x: 0 }
    const perMetre = (spotOf(new Vector3(1, 0, 0), camera, SIZE)?.x ?? 0) - x
    const leftOf = (at: number) =>
      placeTags([tagAt((at - x) / perMetre)], camera, SIZE, AREA)[0]?.left
    expect(leftOf(600)).toBeCloseTo(540)
    expect(leftOf(AREA.left + 10)).toBe(AREA.left)
    expect(leftOf(AREA.right - 10)).toBe(AREA.right - 120)
    expect(leftOf(AREA.right + 100)).toBeUndefined()
  })

  it('are not shown for what is behind the camera', () => {
    const tag: PlacedTag = { kind: 'room', at: new Vector3(0, 0, 10), width: 80 }
    const camera = (z: number) => cameraAt(new Vector3(0, 0, 0), new Vector3(0, 0, z))
    expect(placeTags([tag], camera(1), SIZE, AREA)).not.toEqual([null])
    expect(placeTags([tag], camera(-1), SIZE, AREA)).toEqual([null])
  })

  it('name the rooms, and the equipment of the chosen system', () => {
    const names = (system: 'all' | 'air' | 'heat' | 'none') =>
      tagsOf(building, system, null, null).map(({ name }) => name)
    expect(names('all')).toEqual(['Open office'])
    expect(names('air')).toEqual(['Open office', 'Air handling unit'])
    expect(names('heat')).toEqual([
      'Open office',
      'Air handling unit',
      'Heating water',
      'Heating shut-off valve',
    ])
    expect(names('none')).toEqual([])
  })

  it('name what is under the pointer first, but not equipment that is open', () => {
    const valve = { kind: 'equipment', id: 'shut-off-valve-1' } as const
    const unit = { kind: 'equipment', id: 'ahu-1' } as const
    const ids = (...[selected, hovered]: [typeof unit | null, typeof unit | typeof valve]) =>
      tagsOf(building, 'air', selected, hovered).map(({ id }) => id)
    expect(ids(null, valve)).toEqual(['shut-off-valve-1', 'room-1', 'ahu-1'])
    expect(ids(unit, valve)).toEqual(['shut-off-valve-1'])
    expect(ids(unit, unit)).toEqual([])
  })
})

describe('the labels of the sensors', () => {
  const unit = installation.get('ahu-1')
  if (!unit) throw new Error('The unit is missing')
  const middle = unit.bounds.getCenter(new Vector3())
  const cameras = camerasAround(middle, [1.5, 4, 8, 25])
  const place = (camera: PerspectiveCamera, area = AREA) =>
    placeSensors(
      unit.sensors.map(({ at }) => spotOf(at, camera, SIZE)),
      area,
    )

  it.each([
    ['a usual window', AREA],
    ['the smallest window', { left: 212, right: 620, top: 48, bottom: 580 }],
  ])('never overlap and stay in the free area of %s', (_, area) => {
    for (const camera of cameras) {
      const places = place(camera, area)
      expect(overlapping(places)).toEqual([])
      for (const box of places) {
        if (!box) continue
        expect(box.left).toBeGreaterThanOrEqual(area.left)
        expect(box.left + box.width).toBeLessThanOrEqual(area.right)
        expect(box.top).toBeGreaterThanOrEqual(area.top)
        expect(box.top + box.height).toBeLessThanOrEqual(area.bottom)
      }
    }
  })

  it('are all there when the camera looks at the front of the unit', () => {
    // The unit in the building is turned with its front to the north.
    const places = place(cameraAt(middle.clone().add(new Vector3(1.5, 2, -7)), middle))
    expect(places).toHaveLength(ahu.sensors.length)
    expect(places).not.toContain(null)
  })

  it('show what is measured, and not what is true', () => {
    const labels = sensorLabels(
      withPoints({
        'ahu-1/supply-air': { true_value: 24.3, measured: 18.6 },
        'ahu-1/outdoor-air': { true_value: -10, measured: -9.9 },
        'ahu-1/air-flow': { true_value: 150, measured: 143 },
      }),
      'ahu-1',
    )
    const value = (id: string) => labels.find((label) => label.id === id)?.value
    expect(value('supply-air')).toBe('18.6 °C')
    expect(value('outdoor-air')).toBe('−9.9 °C')
    expect(value('air-flow')).toBe('143 l/s')
  })

  it('show the measured value of every sensor in the recording, with its unit', () => {
    const labels = sensorLabels(building, 'ahu-1')
    expect(labels.map(({ id }) => id)).toEqual(ahu.sensors.map(({ id }) => id))
    let differs = 0
    for (const { id, name, value } of labels) {
      const values = building.points.get(`ahu-1/${id}`)
      const { unit: expected } = ahu.sensors.find((sensor) => sensor.id === id)?.range ?? {}
      const [number, shownUnit] = value.split(' ')
      expect(name).toMatch(/^[A-Z][a-z ]+$/)
      expect(shownUnit).toBe(expected)
      // A label shows at most two decimals, also of the power of a fan in kW.
      expect(Number(number?.replace('−', '-'))).toBeCloseTo(values?.measured as number, 2)
      if (values?.measured !== values?.true_value) differs++
    }
    // Otherwise this would not show which of the two it is.
    expect(differs).toBeGreaterThan(3)
  })

  it('show the measured value on the tag of equipment too', () => {
    const changed = withPoints({ 'ahu-1/air-flow': { true_value: 150, measured: 143 } })
    expect(tagsOf(changed, 'air', null, null).at(-1)?.value).toBe('143 l/s')
  })

  it('say so when a sensor reports nothing', () => {
    const changed = withPoints({ 'ahu-1/supply-air': { true_value: 24.3 } })
    expect(sensorLabels(changed, 'ahu-1').find(({ id }) => id === 'supply-air')?.value).toBe('–')
  })
})

import { Box3, Color, Group, Mesh, Vector3 } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { box, Parts, type Point, roundedBox, sphere } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import {
  type Breaker,
  breakersIn,
  type BreakerState,
  breakerState,
  hasVoltage,
} from './electricity'
import { type EquipmentModel, type Readings, standInPlace } from './model'
import { addMoving, addTelling } from './parts/part'
import { count } from './parts/shapes'
import type { EquipmentType } from './type'

/** What is lower than this hangs on a wall. */
const STANDS_FROM = 1.5

/** Whether it is a cabinet with a main breaker and others behind it. */
export const isSwitchboard = (type: EquipmentType): boolean =>
  breakersIn(type, '').some(({ isMain }) => isMain)

/** How the handle stands, as an angle around x. One that has tripped stops in the middle. */
const HANDLE: Record<BreakerState, number> = { closed: -0.5, tripped: 0.15, open: 0.9 }

/** The colours of the lamps. Yellow is for what happened by itself. */
const LAMP = {
  closed: new Color(0x35ff8a),
  open: new Color(0xff3b30),
  tripped: new Color(0xffb020),
  dead: new Color(0x101010),
}
/** How long the lamp of a tripped breaker is on, and then off, in seconds. */
const BLINKS = 0.6

const SEEN: Record<BreakerState, string> = {
  closed: 'closed',
  open: 'opened by hand',
  tripped: 'tripped',
}

/** One breaker as it is drawn. */
interface Drawn {
  breaker: Breaker
  handle: Group
  lamp: Mesh
  /** A yellow flag that comes out when it trips. */
  flag: Group
  state: BreakerState
  isLive: boolean
}

/** Where a breaker sits, from the middle of the underside of the board, and how large it is. */
interface Place {
  at: Point
  size: number
  /** Of the plate that it sits on, in metres. */
  width: number
  material: 'red' | 'black'
}

/** A switchboard with its breakers. Each has a handle that moves, and a lamp. */
export function createSwitchboard(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const breakers = breakersIn(type, equipment.id)
  const main = breakers.filter(({ isMain }) => isMain)
  const groups = breakers.filter(({ isMain }) => !isMain)
  const still = new Parts()
  const { look } = type
  const isTall = look.size.height_m >= STANDS_FROM
  const { places, screen } = (isTall ? addCabinets : addWallBoard)(still, look.size, groups.length)
  const object = still.build(materials)

  const drawn = [...main, ...groups].flatMap((breaker, i): Drawn[] => {
    const place = places[i]
    if (!place) return []
    const { at, size, material, width } = place
    // Beside the handle, or in the corners of a breaker that is too narrow for that
    const isNarrow = width < 0.3 * size
    const aside = isNarrow ? width / 2 - 0.022 * size : 0.11 * size
    const holder = new Group()
    holder.position.set(...at)
    object.add(holder)
    const lever = new Parts()
    lever.add(material, roundedBox(0.05 * size, 0.11 * size, 0.05 * size, 0.01 * size), [
      0,
      0.035 * size,
      0,
    ])
    const handle = addMoving(holder, breaker.id, lever, materials)
    const mark = new Parts()
    mark.add('ochre', box(0.07 * size, 0.035 * size, 0.012 * size), [
      isNarrow ? 0 : aside,
      (isNarrow ? -0.085 : -0.055) * size,
      -0.012 * size,
    ])
    const flag = addTelling(holder, 'flag', mark, materials)
    flag.visible = false
    const lamp = new Mesh(sphere((isNarrow ? 0.014 : 0.02) * size, 14), materials.signal)
    lamp.name = 'lamp'
    lamp.position.set(aside, (isNarrow ? 0.1 : 0.06) * size, -0.012 * size)
    lamp.userData['signal'] = LAMP.dead
    holder.add(lamp)
    handle.rotation.x = HANDLE.closed
    return [{ breaker, handle, lamp, flag, state: 'closed', isLive: false }]
  })

  const model = standInPlace(equipment, type, object, [], {})
  const placeOf = (measures: string | object): Vector3 => {
    const what = typeof measures === 'object' ? Object.keys(measures)[0] : undefined
    const [x, y, z] = screen
    // The voltage is taken at the main breaker, and the currents below it.
    const below = isTall ? ({ voltage: 0.6, current: 1.3 }[what ?? ''] ?? 0) : 0
    return new Vector3(x, y - below, z).applyMatrix4(object.matrixWorld)
  }
  const sensors = type.sensors.map(({ id, measures }) => ({ id, at: placeOf(measures) }))
  // The meter is its screen, and a breaker is the plate that it sits on.
  const parts = new Map(
    drawn.map(({ breaker, handle }) => {
      const plate = new Box3().setFromObject(handle.parent ?? handle)
      return [breaker.id, plate]
    }),
  )
  const meter = type.body.find((it) => it.type === 'electricity-meter')
  if (meter) {
    const at = new Vector3(...screen).applyMatrix4(object.matrixWorld)
    parts.set(meter.id, new Box3().setFromCenterAndSize(at, new Vector3(0.3, 0.2, 0.1)))
  }

  let isNew = true
  let time = 0
  const show = (it: Drawn, readings: Readings, seconds: number) => {
    const { point, id } = it.breaker
    const isOn = readings.isOn(point)
    it.state = breakerState(isOn, readings.hasTripped?.(point) ?? false)
    it.isLive = hasVoltage(readings.electricity?.(`${equipment.id}/${id}`))
    const wanted = HANDLE[it.state]
    const share = isNew ? 1 : 1 - Math.exp(-seconds * 12)
    it.handle.rotation.x += (wanted - it.handle.rotation.x) * share
    it.flag.visible = it.state === 'tripped'
    const isDark = it.state === 'tripped' && time % (2 * BLINKS) > BLINKS
    it.lamp.userData['signal'] = it.isLive && !isDark ? LAMP[it.state] : LAMP.dead
  }

  return {
    ...model,
    sensors,
    parts,
    update: (readings, seconds) => {
      time += seconds
      for (const it of drawn) show(it, readings, seconds)
      isNew = false
    },
    describe: () => {
      const seen = drawn.map(({ breaker, state, isLive }) => {
        const name = breaker.id.replaceAll('-', ' ')
        return `${name} ${SEEN[state]}${isLive ? '' : ', no voltage'}`
      })
      return `${equipment.name}: ${seen.join('; ')}`
    },
  }
}

interface Built {
  /** The main breaker first, and then the others. */
  places: Place[]
  /** The middle of the screen of the meter. */
  screen: Point
}

type Size = EquipmentType['look']['size']

/**
 * Cabinets that stand on the floor. The first has the meter and the main breaker, and each of the
 * others two breakers behind a clear door.
 */
function addCabinets(still: Parts, { width_m: w, height_m: h, depth_m: d }: Size, groups: number) {
  const cabinets = 1 + Math.max(1, Math.ceil(groups / 2))
  const wide = (w - 0.1) / cabinets
  const deep = d - 0.1
  const front = deep / 2
  const high = h - 0.2
  /** How large it is beside the one in the 3D design. */
  const size = Math.min(1, wide / 0.6)
  still.add('black', box(w - 0.1, 0.1, deep), [0, 0.05, 0])
  const places: Place[] = []
  const middle = (i: number) => (i - (cabinets - 1) / 2) * wide
  for (const i of count(cabinets)) {
    const x = middle(i)
    still.add('casing', roundedBox(wide - 0.02, high, deep, 0.012), [x, 0.1 + high / 2, 0])
    still.add('black', box(0.02, 0.12, 0.03), [x + wide / 2 - 0.055, 1.1, front + 0.02])
    if (i === 0) continue
    still.add('dark', box(wide - 0.14, high * 0.75, 0.01), [x, 1.15, front + 0.005])
    still.add('acrylic', box(wide - 0.12, high * 0.76, 0.006), [x, 1.15, front + 0.06])
  }
  const x = middle(0)
  const screen: Point = [x, 1.7, front + 0.018]
  still.add('black', roundedBox(0.4 * size, 0.3 * size, 0.02, 0.01), [x, 1.7, front + 0.005])
  still.add('screen', box(0.35 * size, 0.25 * size, 0.002), [x, 1.7, front + 0.017])
  for (const row of count(3)) {
    const long = [0.24, 0.17, 0.2][row] ?? 0.2
    const at: Point = [x - (0.13 - long / 2) * size, 1.77 - row * 0.065, front + 0.0186]
    still.add('dark', box(long * size, 0.02, 0.0006), at)
  }
  still.add('dark', roundedBox(0.3 * size, 0.42, 0.06, 0.015), [x, 1.1, front + 0.02])
  places.push({
    at: [x, 1.1, front + 0.075],
    size: 1.7 * size,
    width: 0.3 * 1.7 * size,
    material: 'red',
  })

  for (const i of count(groups)) {
    const [at, up] = [middle(1 + Math.floor(i / 2)), i % 2 === 0 ? 1.5 : 0.78]
    still.add('white', roundedBox(0.34 * size, 0.24, 0.05, 0.01), [at, up, front + 0.03])
    still.add('copper', box(0.4 * size, 0.03, 0.02), [at, up + 0.2, front + 0.02])
    // The rest of the group, which nobody needs to touch
    for (const k of count(6)) {
      const small: Point = [at + (k - 2.5) * 0.066 * size, up - 0.27, front + 0.025]
      still.add('white', roundedBox(0.045 * size, 0.09, 0.03, 0.005), small)
    }
    places.push({ at: [at, up, front + 0.075], size, width: 0.34 * size, material: 'black' })
  }
  return { places, screen } satisfies Built
}

/** A small board on a wall: its main breaker on top, and rows of narrow breakers below. */
function addWallBoard(still: Parts, { width_m: w, height_m: h, depth_m: d }: Size, groups: number) {
  const front = d / 2
  still.add('casing', roundedBox(w, h, d - 0.02, 0.012), [0, h / 2, -0.01])
  still.add('dark', box(w * 0.8, h * 0.74, 0.01), [0, h * 0.47, front - 0.008])
  still.add('black', box(0.012, 0.07, 0.014), [w / 2 - 0.03, h / 2, front - 0.004])

  const screen: Point = [-w * 0.22, h * 0.92, front - 0.008]
  still.add('black', roundedBox(w * 0.26, h * 0.09, 0.01, 0.003), screen)
  still.add('screen', box(w * 0.22, h * 0.065, 0.002), [screen[0], screen[1], front - 0.002])

  const places: Place[] = []
  const add = (at: Point, wide: number, high: number, material: Place['material']) => {
    still.add('white', roundedBox(wide, high, 0.03, 0.005), [at[0], at[1], front + 0.005])
    places.push({ at: [at[0], at[1], front + 0.026], size: high / 0.24, width: wide, material })
  }
  add([0, h * 0.72, 0], 0.13, 0.15, 'red')
  const inRow = 6
  const rows = Math.max(1, Math.ceil(groups / inRow))
  const [apart, down] = [(w * 0.72) / inRow, (h * 0.46) / rows]
  for (const i of count(groups)) {
    const [row, k] = [Math.floor(i / inRow), i % inRow]
    const at: Point = [(k - (inRow - 1) / 2) * apart, h * 0.6 - (row + 0.55) * down, 0]
    add(at, apart * 0.86, Math.min(0.15, down * 0.72), 'black')
  }
  return { places, screen } satisfies Built
}

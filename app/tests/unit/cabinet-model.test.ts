import {
  type BufferGeometry,
  Color,
  InstancedMesh,
  Matrix4,
  MeshStandardNodeMaterial,
  type Object3D,
  PerspectiveCamera,
  Vector3,
} from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import { shareOfWarmth, whiteOf } from '../../src/renderer/equipment/cabinet'
import {
  DEFROST,
  GOODS_LIMITS,
  isCabinet,
  LAMP_WORDS,
  LAMPS,
  limitsOf,
  stateOfCabinet,
} from '../../src/renderer/equipment/cold-goods'
import { Installation } from '../../src/renderer/equipment/installation'
import type { EquipmentModel, Readings } from '../../src/renderer/equipment/model'
import { typeIn } from '../../src/renderer/equipment/type'
import { spillNow, spillStreams } from '../../src/renderer/flows/cold-air'
import { colourOfGoods } from '../../src/renderer/flows/scales'
import { lookOf } from '../../src/renderer/flows/streams'
import { distanceToFit } from '../../src/renderer/scene/camera'
import { Fades } from '../../src/renderer/scene/fade'
import type { Materials, Warmth } from '../../src/renderer/scene/materials'
import {
  type Building,
  firstMoment,
  nextMoment,
  type StateMessage,
} from '../../src/renderer/state/building'
import {
  cabinetControls,
  cabinetFacts,
  cabinetsInWords,
  cabinetStatus,
  cabinetSteps,
  cabinetTrend,
  hoursLeft,
  timeLeftInWords,
} from '../../src/renderer/ui/details/cabinets'
import { equipmentInWords } from '../../src/renderer/ui/details/equipment'
import source from '../../../core/src/physics/goods.rs?raw'
import type { Model, PointValues } from '../../src/shared/api'
// What the core calculated for buildings/cabinets. record-cabinets.ts says how to record it again.
import recording from '../fixtures/cabinets.jsonl?raw'
import { distance, EYES, seenBy } from './colour-blindness'

type Moment = 'running' | 'defrosting' | 'stopped' | 'tooWarm'

const recorded = Object.assign(
  {},
  ...recording
    .trimEnd()
    .split('\n')
    .map((line) => JSON.parse(line) as object),
) as Record<Moment, StateMessage> & { model: Model }
const { model } = recorded
const at = (moment: Moment): Building => firstMoment(model, recorded[moment])

/** Stands in for the library, which needs a browser to load its images. */
const shared = new MeshStandardNodeMaterial()
const materials = new Proxy({} as Materials, { get: () => shared })

function built(of: Model = model): Installation {
  const installation = new Installation(materials)
  installation.build(of)
  return installation
}

const readingsOf = ({ points, frost, cases, withoutPower }: Building): Readings => ({
  number: (point) => {
    // As in the app, which shows only what is true. A status is only measured.
    const value = points.get(point)?.true_value
    return typeof value === 'number' ? value : undefined
  },
  status: (point) => {
    const status = points.get(point)?.measured
    return typeof status === 'number' ? status : undefined
  },
  isOn: (point) => {
    const values = points.get(point)
    return (values?.true_value ?? values?.commanded) === true
  },
  hasPower: (id) => !withoutPower.has(id),
  frost: (part) => frost?.[part],
  case: (part) => cases?.[part],
})

/** A cabinet as it is at a moment, with other values at some of its points. */
function shown(
  id: string,
  moment: Moment,
  other: Record<string, boolean | number> = {},
  seconds = 0,
): EquipmentModel {
  const cabinet = built().all.find((it) => it.id === id)
  if (!cabinet) throw new Error(`There is no ${id}`)
  const building = withValues(at(moment), id, other)
  // Time stands still, so that everything is in its place at once.
  for (let i = 0; i < 4; i++) cabinet.update(readingsOf(building), 0)
  if (seconds > 0) cabinet.update(readingsOf(building), seconds)
  return cabinet
}

function withValues(
  building: Building,
  id: string,
  values: Record<string, boolean | number>,
): Building {
  const points = new Map(building.points)
  for (const [name, value] of Object.entries(values)) {
    const before: Partial<PointValues> = points.get(`${id}/${name}`) ?? {}
    points.set(`${id}/${name}`, {
      ...before,
      ...(before.true_value === undefined ? { commanded: value } : { true_value: value }),
    })
  }
  return { ...building, points }
}

const named = (object: Object3D, name: string): Object3D[] => {
  const all: Object3D[] = []
  object.traverse((child) => {
    if (child.name === name) all.push(child)
  })
  return all
}
const one = (object: Object3D, name: string): Object3D => {
  const [first] = named(object, name)
  if (!first) throw new Error(`There is no ${name}`)
  return first
}
/** Whether it is in the picture, with everything that it stands in. */
function isSeen(object: Object3D): boolean {
  return object.visible && (object.parent === null || isSeen(object.parent))
}
const warmthOf = (cabinet: EquipmentModel): Warmth =>
  named(cabinet.object, 'goods')[0]?.userData['warmth'] as Warmth
const lampOf = (cabinet: EquipmentModel): Color =>
  one(cabinet.object, 'lamp').userData['signal'] as Color & object
const hex = (colour: Color) => `#${colour.getHexString()}`

/** Where each door or lid is, as a turn and a place. */
function leavesOf(cabinet: EquipmentModel): number[][] {
  const mesh = named(cabinet.object, 'leaves')
    .flatMap(({ children }) => children)
    .find((it) => it instanceof InstancedMesh)
  if (!mesh) throw new Error('It has no doors')
  return Array.from({ length: mesh.count }, (_, i) => {
    const place = new Matrix4()
    mesh.getMatrixAt(i, place)
    return place.elements
  })
}

const CABINETS = model.equipment.filter(({ type }) => {
  const found = typeIn(model, type)
  return found && isCabinet(found)
})

describe('the lamp of a cabinet', () => {
  // A window of 1440 x 900, with its panels beside the picture.
  const SIZE = { width: 1440, height: 900 }
  const INSETS = { left: 211 + 150, right: 336 + 150, top: 48, bottom: 80 }

  const WITH_LAMP = model.equipment.filter(({ type }) => type !== 'gas-cooler').map(({ id }) => id)

  it.each(WITH_LAMP)('of %s is in the picture of its close-up', (id) => {
    const { object, bounds } = shown(id, 'running')
    const fades = new Fades(() => true)
    fades.prepare(object)
    const direction = new Vector3(-0.22, 0.27, 1).transformDirection(object.matrixWorld)
    const camera = new PerspectiveCamera(30, SIZE.width / SIZE.height)
    const away = distanceToFit(bounds, direction.toArray(), camera.fov, SIZE, INSETS)
    bounds.getCenter(camera.position).addScaledVector(direction, away)
    fades.leaveOutTiny(camera, SIZE.height)
    expect(one(object, 'lamp').layers.isEnabled(0)).toBe(true)
  })
})

describe('the cabinets of the library', () => {
  it('are all drawn with goods, a lamp and a place for each sensor', () => {
    expect(CABINETS.map(({ id }) => id)).toEqual([
      'dairy-cabinet',
      'meat-cabinet',
      'drinks-cabinet',
      'deli-counter-1',
      'tall-freezer-1',
      'freezer-island-1',
      'plug-in-cabinet-1',
    ])
    for (const { id } of CABINETS) {
      const cabinet = shown(id, 'running')
      expect(named(cabinet.object, 'goods').length, id).toBeGreaterThan(0)
      expect(lampOf(cabinet), id).toBeInstanceOf(Color)
      for (const { at: place, id: sensor } of cabinet.sensors) {
        expect(cabinet.bounds.distanceToPoint(place), `${id} ${sensor}`).toBeLessThan(0.1)
      }
    }
  })

  it('know the same limits for goods as the core', () => {
    const rows = [...source.matchAll(/Self::\w+ => \((-?[\d.]+), (-?[\d.]+)\)/g)]
    expect(GOODS_LIMITS).toEqual(
      rows.map(([, atMost, inDefrost]) => ({
        atMost: Number(atMost),
        atMostInDefrost: Number(inDefrost),
      })),
    )
  })
})

describe('frost', () => {
  it('lies on the coil as the core has calculated it, and melts away in a defrost', () => {
    const before = shown('tall-freezer-1', 'running').describe()
    const melting = shown('tall-freezer-1', 'defrosting').describe()
    expect(before).toMatch(/coil with frost in \d+(\.\d+)? % of its gaps/)
    const inGaps = (text: string) => Number(/frost in ([\d.]+) %/.exec(text)?.[1])
    const part = 'tall-freezer-1/coil'
    for (const [moment, text] of [
      ['running', before],
      ['defrosting', melting],
    ] as const) {
      expect(inGaps(text)).toBeCloseTo((at(moment).frost?.[part]?.filled ?? 0) * 100, 0)
    }
    expect(melting).toContain('blue, defrosting')
  })

  describe('that leaves the coil', () => {
    const WATER = 'water runs from the coil'
    /** The freezer, with this much frost and water that runs off it. */
    const coil = (moment: Moment, kg: number, drains: number): Readings => {
      const readings = readingsOf(at(moment))
      return {
        ...readings,
        frost: (part) => {
          const now = readings.frost?.(part)
          return now && { ...now, mass: kg, drains }
        },
      }
    }
    const freezer = (): EquipmentModel => {
      const found = built().all.find(({ id }) => id === 'tall-freezer-1')
      if (!found) throw new Error('There is no freezer')
      return found
    }

    it('runs off as water while it melts, and is gone soon after', () => {
      const cabinet = freezer()
      cabinet.update(coil('defrosting', 0.2, 1.5), 0.1)
      expect(cabinet.describe()).toContain(WATER)
      for (let i = 0; i < 30; i++) cabinet.update(coil('running', 0, 0), 0.1)
      expect(cabinet.describe()).not.toContain(WATER)
    })

    it('is no water while it grows, or while dry air takes it back', () => {
      for (const masses of [
        [0.267, 0.268, 0.269],
        [0.269, 0.268, 0.267],
      ]) {
        const cabinet = freezer()
        for (const mass of masses) {
          cabinet.update(coil('running', mass, 0), 0.1)
          expect(cabinet.describe()).not.toContain(WATER)
        }
      }
    })

    it('is no water after a jump in a recording that stands still', () => {
      const cabinet = freezer()
      for (let i = 0; i < 4; i++) cabinet.update(coil('running', 0.27, 0), 0)
      cabinet.update(coil('running', 0, 0), 0)
      expect(cabinet.describe()).not.toContain(WATER)
      // Into a defrost, and out of it again.
      cabinet.update(coil('defrosting', 0.2, 1.5), 0)
      expect(cabinet.describe()).toContain(WATER)
      let drops: InstancedMesh | undefined
      cabinet.object.traverse((it) => {
        if (it instanceof InstancedMesh && it.parent?.name === 'melted-frost') drops = it
      })
      const places = new Set<number>()
      const place = new Matrix4()
      for (let i = 0; i < (drops?.count ?? 0); i++) {
        drops?.getMatrixAt(i, place)
        places.add(place.elements[12])
      }
      expect(places.size, 'the drops are not all in one place').toBeGreaterThan(5)
      cabinet.update(coil('running', 0, 0), 0)
      expect(cabinet.describe()).not.toContain(WATER)
    })
  })
})

describe('the cooler under the ceiling of a cold room', () => {
  const ID = 'chilled-cooler'
  const WATER = 'water runs from the coil'
  const coolerNow = (readings: Partial<Readings> = {}, seconds = 0.1): EquipmentModel => {
    const cooler = built().all.find(({ id }) => id === ID)
    if (!cooler) throw new Error('There is no cooler')
    cooler.update({ ...readingsOf(at('running')), ...readings }, seconds)
    return cooler
  }
  const lampOf = (cooler: EquipmentModel) =>
    (one(cooler.object, 'lamp').userData['signal'] as Color).getHexString()

  it('has a lamp that tells how it is', () => {
    const points = at('running').points
    const goods = (celsius: number) => ({
      number: (point: string) =>
        point === `${ID}/goods` ? celsius : (points.get(point)?.true_value as number | undefined),
    })
    for (const [readings, state] of [
      [{}, 'cooling'],
      [{ status: () => DEFROST.melting }, 'defrosting'],
      [{ isOn: () => false }, 'off'],
      [{ hasPower: () => false }, 'no-power'],
      [goods(20), 'too-warm'],
    ] as const) {
      const cooler = coolerNow(readings)
      expect(cooler.describe()).toContain(`lamp ${LAMP_WORDS[state]}`)
      expect(lampOf(cooler)).toBe(new Color(LAMPS[state]).getHexString())
    }
  })

  it('lets as much water run as the core says, while it melts', () => {
    const before = readingsOf(at('running')).frost?.(`${ID}/coil`)
    if (!before) throw new Error('There is no frost')
    const melting = (drains: number) => ({
      status: () => DEFROST.melting,
      frost: () => ({ ...before, drains }),
    })
    const cooler = coolerNow(melting(1))
    expect(cooler.describe()).toContain(WATER)
    expect(isSeen(one(cooler.object, 'melted-frost'))).toBe(true)
    for (const readings of [{}, melting(0)]) {
      const dry = coolerNow(readings)
      expect(dry.describe()).not.toContain(WATER)
      expect(isSeen(one(dry.object, 'melted-frost'))).toBe(false)
    }
  })

  it('is said to let the air of its room warm when it is off, and not that of a cabinet', () => {
    const hint = (id: string) => {
      const [first] = cabinetControls(at('running'), id) ?? []
      return first?.kind === 'switch' ? first.hint?.(false).text : undefined
    }
    expect(hint(ID)).toContain('The air in the room warms at once')
    expect(hint('dairy-cabinet')).toContain('The air in the cabinet warms at once')
  })
})

describe('what the core tells of the cases', () => {
  it('stays as it was when a message does not tell of them', () => {
    const before = at('stopped')
    expect(before.cases?.['freezer-island-1/case']?.mist).toBeGreaterThan(0)
    const { cases: _cases, ...silent } = recorded.stopped
    const after = nextMoment(before, { ...silent, points: {}, activity: [] })
    expect(after.cases).toBe(before.cases)
    const cases = { 'freezer-island-1/case': { spill: 3, mist: 0 } }
    expect(nextMoment(after, { ...silent, points: {}, cases }).cases).toEqual(cases)
  })
})

describe('mist on the glass', () => {
  it('makes it whiter the more there is, and never quite hides the goods', () => {
    const amounts = [0, 2, 10, 25, 60].map(whiteOf)
    expect(amounts[0]).toBe(0)
    expect(amounts).toEqual(amounts.toSorted((a, b) => a - b))
    expect(amounts.at(-1)).toBeLessThan(1)
  })

  it('is on the lids of an island that stood open, and not on others', () => {
    const misted = shown('freezer-island-1', 'stopped')
    expect(one(misted.object, 'caseGlass').userData['mist']).toBeGreaterThan(0.5)
    expect(misted.describe()).toMatch(/mist/)
    const clear = shown('freezer-island-1', 'running')
    expect(one(clear.object, 'caseGlass').userData['mist']).toBe(0)
    expect(clear.describe()).toContain('clear glass')
  })
})

describe('doors and lids', () => {
  it('open as many as customers hold open', () => {
    const closed = leavesOf(shown('dairy-cabinet', 'running', { door: 0 }))
    const moved = (open: number) =>
      leavesOf(shown('dairy-cabinet', 'running', { door: open })).filter((place, i) =>
        place.some((value, k) => Math.abs(value - (closed[i]?.[k] ?? 0)) > 1e-4),
      ).length
    expect([0, 1, 2, 3].map(moved)).toEqual([0, 1, 2, 3])
  })

  it('open over a moment and not at once while time passes', () => {
    const cabinet = shown('dairy-cabinet', 'running', { door: 0 })
    const closed = leavesOf(cabinet)
    const open = readingsOf(withValues(at('running'), 'dairy-cabinet', { door: 3 }))
    cabinet.update(open, 0.05)
    const [first] = leavesOf(cabinet)
    for (let i = 0; i < 60; i++) cabinet.update(open, 0.05)
    const [last] = leavesOf(cabinet)
    const turned = (place: number[] | undefined) =>
      Math.abs((place?.[2] ?? 0) - (closed[0]?.[2] ?? 0))
    expect(turned(first)).toBeLessThan(turned(last) / 2)
    expect(cabinet.describe()).toContain('3 doors open')
  })

  it('are not there on a cabinet that has none, and slide in when they are fitted', () => {
    const installation = built()
    const drinks = () => {
      const found = installation.all.find(({ id }) => id === 'drinks-cabinet')
      if (!found) throw new Error('There are no drinks')
      return found
    }
    const building = at('running')
    for (let i = 0; i < 4; i++) drinks().update(readingsOf(building), 0)
    expect(one(drinks().object, 'leaves').visible).toBe(false)
    expect(drinks().describe()).toContain('no doors')

    const fitted: Model = {
      ...model,
      equipment: model.equipment.map((it) =>
        it.id === 'drinks-cabinet'
          ? { ...it, sizes: { ...it.sizes, front: { value: 1, source: 'A test' } } }
          : it,
      ),
    }
    installation.build(fitted)
    drinks().update(readingsOf(building), 0.1)
    const leaves = one(drinks().object, 'leaves')
    expect(leaves.visible).toBe(true)
    const before = leaves.scale.x
    expect(before).toBeLessThan(0.5)
    for (let i = 0; i < 60; i++) drinks().update(readingsOf(building), 0.1)
    expect(leaves.scale.x).toBe(1)
  })
})

describe('the night blind', () => {
  it('comes down when the lights go off, only on an open cabinet', () => {
    const day = shown('drinks-cabinet', 'running')
    expect(one(day.object, 'night-blind').visible).toBe(false)
    const night = shown('drinks-cabinet', 'stopped')
    const blind = one(night.object, 'night-blind')
    expect([blind.visible, blind.scale.y]).toEqual([true, 1])
    expect(night.describe()).toContain('lights off')
    expect(night.describe()).toContain('night blind down')
    const fitted = shown('dairy-cabinet', 'stopped', { 'night-blind': 100 })
    expect(named(fitted.object, 'night-blind').some(({ visible }) => visible)).toBe(false)
  })
})

describe('many cabinets from afar', () => {
  const building = at('tooWarm')
  const installation = built()
  installation.join()
  const crowd = one(installation.object, 'crowd')
  const warm = installation.all.find(({ id }) => id === 'meat-cabinet')
  if (!warm) throw new Error('There is no meat')
  const look = (metres: number) => {
    for (let i = 0; i < 5; i++) {
      installation.update(readingsOf(building), 0)
      for (const model of installation.all) model.seenFrom?.(metres)
      installation.gather()
    }
  }
  /** How many packages and doors the meshes for all of them show. */
  const drawn = (name: string): number =>
    named(crowd, name).reduce((sum, mesh) => {
      if (!(mesh instanceof InstancedMesh)) return sum
      const place = new Matrix4()
      const all = Array.from({ length: mesh.count }, (_, i) => {
        mesh.getMatrixAt(i, place)
        return place.determinant() === 0 ? 0 : 1
      })
      return sum + all.reduce<number>((some, it) => some + it, 0)
    }, 0)
  const ownGoods = () => named(warm.object, 'goods').filter(isSeen)

  it('are drawn together, and by themselves when the camera comes near', () => {
    look(40)
    const together = drawn('goods')
    expect(together).toBeGreaterThan(300)
    expect(ownGoods()).toEqual([])
    look(5)
    expect(drawn('goods')).toBe(0)
    expect(ownGoods().length).toBeGreaterThan(0)
    look(40)
    expect(drawn('goods')).toBe(together)
  })

  it('still show how warm the goods of each one are', () => {
    look(40)
    const colours = new Set<string>()
    for (const mesh of named(crowd, 'goods')) {
      if (!(mesh instanceof InstancedMesh)) continue
      const warmth = (mesh.geometry as BufferGeometry).getAttribute('warmth')
      for (let i = 0; i < warmth.count; i++) {
        const colour = new Color(warmth.getX(i), warmth.getY(i), warmth.getZ(i))
        colours.add(`${hex(colour)} ${warmth.getW(i).toFixed(2)}`)
      }
    }
    for (const { id } of CABINETS) {
      const cabinet = installation.all.find((it) => it.id === id)
      const warmth = cabinet && warmthOf(cabinet)
      if (!warmth) throw new Error(`There are no goods in ${id}`)
      expect(colours, id).toContain(`${hex(warmth.colour)} ${warmth.share.toFixed(2)}`)
    }
  })

  it('leave a cabinet by itself while it fades', () => {
    look(40)
    const meshes = named(warm.object, 'goods')
    for (const mesh of meshes) mesh.userData['fade'] = 0.5
    look(40)
    expect(ownGoods().length).toBeGreaterThan(0)
    for (const mesh of meshes) mesh.userData['fade'] = 0
  })
})

describe('the colour of the goods', () => {
  it('follows their temperature, and a mark is there when they are too warm', () => {
    const cold = shown('meat-cabinet', 'running')
    const warm = shown('meat-cabinet', 'tooWarm')
    const limit = GOODS_LIMITS[1]?.atMost ?? 0
    for (const [cabinet, moment] of [
      [cold, 'running'],
      [warm, 'tooWarm'],
    ] as const) {
      const goods = at(moment).points.get('meat-cabinet/goods')?.true_value as number
      expect(hex(warmthOf(cabinet).colour)).toBe(hex(colourOfGoods(goods - limit)))
      expect(warmthOf(cabinet).share).toBeCloseTo(shareOfWarmth(goods - limit), 6)
    }
    expect(one(cold.object, 'too-warm').visible).toBe(false)
    expect(one(warm.object, 'too-warm').visible).toBe(true)
    expect(warm.describe()).toContain('marked as too warm')
  })

  it('takes over more and more of their own colour', () => {
    const shares = [-10, -3, -2, -1, 0, 1, 5].map(shareOfWarmth)
    expect(shares).toEqual(shares.toSorted((a, b) => a - b))
    expect(shares[0]).toBeLessThan(0.2)
    expect(shares.at(-1)).toBeGreaterThan(0.8)
  })

  it('lets frozen goods be a little warmer during a defrost', () => {
    const goods = -16
    const state = (defrost: number) =>
      stateOfCabinet({ hasPower: true, isOn: true, defrost, goods }, GOODS_LIMITS[3])
    expect(state(DEFROST.none)).toBe('too-warm')
    expect(state(DEFROST.melting)).toBe('defrosting')
  })
})

describe('the lamp', () => {
  it('tells what the cabinet does', () => {
    const colour = (...args: Parameters<typeof shown>) => hex(lampOf(shown(...args)))
    expect(colour('dairy-cabinet', 'running')).toBe(LAMPS.cooling)
    expect(colour('tall-freezer-1', 'defrosting')).toBe(LAMPS.defrosting)
    expect(colour('dairy-cabinet', 'running', { on: false })).toBe(LAMPS.off)
    expect(colour('meat-cabinet', 'tooWarm')).toBe(LAMPS['off-too-warm'])
    expect(shown('meat-cabinet', 'tooWarm').describe()).toContain(LAMP_WORDS['off-too-warm'])
  })

  it('blinks when the goods are too warm, for those who cannot tell its colour', () => {
    const cabinet = shown('meat-cabinet', 'tooWarm')
    const readings = readingsOf(at('tooWarm'))
    const seen = new Set<string>()
    for (let i = 0; i < 40; i++) {
      cabinet.update(readings, 0.05)
      seen.add(hex(lampOf(cabinet)))
    }
    expect(seen.size).toBe(2)
  })
})

describe('colour blindness', () => {
  /** About two and a half times what can just be seen side by side. */
  const CLEAR = 0.05
  const eyes = Object.keys(EYES) as (keyof typeof EYES)[]

  it.each(eyes)('leaves cold goods, goods near the limit and warm ones apart for the %s', (eye) => {
    const steps = [-6, -2, 0, 1, 4]
    const colours = steps.map((over) => seenBy(eye, colourOfGoods(over, new Color())))
    colours.forEach((a, i) => {
      colours.slice(i + 1).forEach((b, k) => {
        const which = `${String(steps[i])} and ${String(steps[i + k + 1])} K over the limit`
        expect(distance(a, b), which).toBeGreaterThan(CLEAR)
      })
    })
  })

  it.each(eyes)('leaves the lamps apart for the %s', (eye) => {
    const lamps = [...new Set(Object.values(LAMPS))]
    const colours = lamps.map((it) => seenBy(eye, new Color(it)))
    colours.forEach((a, i) => {
      colours.slice(i + 1).forEach((b, k) => {
        const which = `${String(lamps[i])} and ${String(lamps[i + k + 1])}`
        expect(distance(a, b), which).toBeGreaterThan(CLEAR)
      })
    })
  })
})

describe('cold air', () => {
  const building = at('running')
  const streams = spillStreams(built().all, model)
  const spillOf = (id: string) => {
    const stream = streams.find(({ flow }) => flow.startsWith(`${id}/`))
    if (!stream) throw new Error(`No air falls out of ${id}`)
    const flow = spillNow(stream, building)
    return { stream, flow, look: lookOf(stream, flow?.flow ?? 0) }
  }

  it('goes round in every cabinet', () => {
    const ways = built().waysThroughParts
    for (const { id } of CABINETS) {
      for (const part of ['coil', 'case']) {
        expect(ways.get(`${id}/${part}/air`)?.branches?.length, `${id} ${part}`).toBeGreaterThan(1)
      }
    }
  })

  it('falls out of a cabinet without doors and runs along the floor', () => {
    const { stream, flow, look } = spillOf('drinks-cabinet')
    expect(flow?.flow).toBe(building.cases?.['drinks-cabinet/case']?.spill)
    expect(look.strength).toBeGreaterThan(0.3)
    const [first, last] = [stream.route[0], stream.route.at(-1)]
    expect(first?.[1]).toBeGreaterThan(last?.[1] ?? 0)
    expect(last?.[1]).toBeLessThan(0.15)
    // It gets warmer on its way.
    expect(flow?.end).toBeGreaterThan(flow?.start ?? 0)
  })

  it('stays behind closed doors', () => {
    expect(spillOf('dairy-cabinet').look.strength).toBe(0)
  })
})

describe('the details of a cabinet', () => {
  const samples = (...values: number[]) =>
    values.map((value, i) => ({ seconds: i * 300, value, low: value, high: value }))

  it('tell how long the goods last at the present rate', () => {
    // 1 K an hour
    const warming = samples(2, 2 + 1 / 12, 2 + 2 / 12)
    expect(hoursLeft(warming, 4)).toBeCloseTo(4 - 2 - 2 / 12, 6)
    expect(timeLeftInWords(hoursLeft(warming, 4))).toBe('1 h 50 min at this rate')
    expect(hoursLeft(samples(2, 2, 2), 4)).toBeNull()
    expect(hoursLeft(samples(3, 2, 1), 4)).toBeNull()
    expect(hoursLeft(samples(2), 4)).toBeUndefined()
    expect(hoursLeft(samples(5, 5), 4)).toBe(0)
    expect(timeLeftInWords(0.5)).toBe('30 min at this rate')
    expect(timeLeftInWords(100)).toBe('More than 2 days')
  })

  it('have the chart, the facts and the controls of the design', () => {
    const building = at('running')
    expect(cabinetTrend(building, 'dairy-cabinet')).toMatchObject({
      title: 'Air and goods',
      lines: [{ point: 'dairy-cabinet/goods' }, { point: 'dairy-cabinet/air' }],
    })
    expect(cabinetFacts(building, 'dairy-cabinet', [])?.map(({ name }) => name)).toEqual([
      'Goods',
      'Goods may be',
      'Time until then',
      'Cooling',
      'Coil',
      'Ice on the coil',
    ])
    const controls = (id: string) => cabinetControls(building, id)?.map(({ name }) => name)
    expect(controls('dairy-cabinet')).toEqual([
      'Cooling on',
      'Doors fitted',
      'Doors held open',
      'Lights on',
      'Air setpoint',
      'Defrost now',
    ])
    expect(controls('drinks-cabinet')).not.toContain('Doors held open')
    expect(controls('freezer-island-1')).toContain('Lids held open')
    expect(controls('chilled-cooler')).toEqual(['Cooling on', 'Air setpoint', 'Defrost now'])
    const rows = equipmentInWords(building, 'dairy-cabinet')?.rows
    expect(rows?.slice(0, 2).map(({ name }) => name)).toEqual(['Air', 'Expansion valve'])
    expect(rows?.[0]).toMatchObject({ commanded: expect.stringContaining('°C') as string })
  })

  it('say in a word what it does', () => {
    expect(cabinetStatus(at('running'), 'dairy-cabinet')?.light).toBe('good')
    expect(cabinetStatus(at('defrosting'), 'tall-freezer-1')?.text).toBe('Defrosting')
    expect(cabinetStatus(at('tooWarm'), 'meat-cabinet')).toEqual({
      light: 'bad',
      text: 'Off, goods too warm',
    })
  })

  it('explain it in three steps', () => {
    const steps = cabinetSteps(at('running'), 'dairy-cabinet')
    expect(steps?.map(({ title }) => title)).toEqual([
      'A curtain of cold air',
      'The goods warm up slowly',
      'The coil takes the heat away',
    ])
    expect(steps?.[1]?.text).toContain('may not pass 8.0 °C')
    expect(cabinetSteps(at('running'), 'drinks-cabinet')?.[0]?.text).toContain(
      'spills into the aisle',
    )
  })
})

describe('the list of all cabinets', () => {
  it('begins with the one whose goods are nearest to their limit', () => {
    const building = at('tooWarm')
    const listed = cabinetsInWords(building)
    const meat = listed.findIndex(({ id }) => id === 'meat-cabinet')
    expect(listed[meat]).toMatchObject({ light: 'bad', isTooWarm: true })
    expect(listed[meat]?.note).toMatch(/^\d\.\d K too warm$/)
    expect(listed.findIndex(({ isTooWarm }) => !isTooWarm)).toBeGreaterThan(meat)
    const left = listed.map(({ id }) => {
      const equipment = model.equipment.find((it) => it.id === id)
      const limits = equipment && limitsOf(model, equipment)
      return (limits?.atMost ?? 0) - (building.points.get(`${id}/goods`)?.true_value as number)
    })
    expect(left).toEqual(left.toSorted((a, b) => a - b))
    // The coolers of the cold rooms keep goods cold too.
    expect(listed.map(({ id }) => id)).toContain('chilled-cooler')
  })
})

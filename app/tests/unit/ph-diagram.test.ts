import { describe, expect, it } from 'vitest'
import { cyclesOf, sideWith } from '../../src/renderer/flows/cycle'
import { saturationOf } from '../../src/renderer/flows/saturation'
import { type Building, firstMoment, type StateMessage } from '../../src/renderer/state/building'
import { accuracyInWords } from '../../src/renderer/ui/details/accuracy'
import { sensorLabels } from '../../src/renderer/ui/labels'
import {
  cornersOf,
  pictureOf,
  type Picture,
  pointOn,
  statesInWords,
} from '../../src/renderer/ui/ph-diagram'
import { View } from '../../src/renderer/ui/view'
import type { Model, RefrigerantCircuit, RefrigerantPlace } from '../../src/shared/api'
// What the core calculated for the office. record-cooling.ts says how to record it again.
import recording from '../fixtures/office-cooling.jsonl?raw'
import deviations from '../../../validation/deviations.md?raw'

type Moment = 'running' | 'defrosting' | 'stopped'

const recorded = Object.assign(
  {},
  ...recording
    .trimEnd()
    .split('\n')
    .map((line) => JSON.parse(line) as object),
) as Record<Moment, StateMessage> & { model: Model }
const at = (moment: Moment): Building => firstMoment(recorded.model, recorded[moment])

const CHILLER = 'chiller-1'
const PLANT = 'refrigeration-plant-1'
const SIZE = { width: 300, height: 240 }

function draw(building: Building, equipment: string): Picture {
  const cycles = cyclesOf(building, equipment)
  const [first] = cycles
  if (!first) throw new Error(`${equipment} has no cycle`)
  return pictureOf(cycles, cornersOf(building, cycles), saturationOf(first.designation), SIZE)
}

/** The building with other circuits, as the core could have calculated them. */
function changed(moment: Moment, change: (circuit: RefrigerantCircuit) => RefrigerantCircuit) {
  const building = at(moment)
  return { ...building, refrigerant_circuits: (building.refrigerant_circuits ?? []).map(change) }
}

const isOf = (equipment: string) => (it: RefrigerantCircuit) =>
  it.places.some((place) => place.at.equipment === equipment)

/** A cycle with CO₂ in the chiller that never condenses: pressure in kPa, enthalpy in kJ/kg, and °C. */
const HOT_DAY = {
  'suction-gas': [2650, 445, -2, 'gas', 1],
  'hot-gas': [10_000, 520, 108, 'supercritical', 1],
  condensed: [9_980, 310, 37, 'supercritical', 0],
  liquid: [9_970, 309, 36.8, 'supercritical', 0],
  'after-expansion-valve': [2700, 309, -9, 'mixture', 0.52],
} as const

const withCarbonDioxide = (): Building =>
  changed('running', (circuit) => {
    if (!isOf(CHILLER)(circuit)) return circuit
    const places = circuit.places.flatMap((place): RefrigerantPlace[] => {
      if (place.at.type !== 'between') return []
      const made = HOT_DAY[place.at.place as keyof typeof HOT_DAY]
      const [pressure, enthalpy, temperature, phase, gas_share] = made
      return [{ at: place.at, pressure, enthalpy, temperature, phase, gas_share }]
    })
    return { ...circuit, refrigerant: 'Carbon dioxide', designation: 'R744', places }
  })

describe('the saturation curve', () => {
  it.each([
    ['R290', 4251, 555],
    ['R744', 7377, 332],
  ])('of %s comes from its table, and closes in the critical point', (name, pressure, enthalpy) => {
    const curve = saturationOf(name)
    if (!curve) throw new Error(`There is no table for ${name}`)
    expect(curve.critical.pressure).toBeCloseTo(pressure, -1)
    expect(curve.critical.enthalpy).toBeCloseTo(enthalpy, -1)
    expect(curve.liquid.at(-1)).toMatchObject(curve.critical)
    for (const [i, { pressure: at, enthalpy: gas }] of curve.gas.entries()) {
      expect(curve.liquid[i]?.pressure).toBe(at)
      expect(gas).toBeGreaterThan(curve.liquid[i]?.enthalpy ?? Infinity)
    }
  })

  it('has the boiling points of propane', () => {
    const boils = saturationOf('R290')?.liquid.find((it) => it.pressure >= ONE_ATMOSPHERE)
    expect(boils?.temperature).toBeGreaterThan(-43)
    expect(boils?.temperature).toBeLessThan(-40)
  })

  it('is missing for a refrigerant without a table, and the cycle is drawn without it', () => {
    expect(saturationOf('R000')).toBeUndefined()
    const building = changed('running', (it) => ({ ...it, designation: 'R000' }))
    const { curve, zones, sides } = draw(building, CHILLER)
    expect(curve).toEqual([])
    expect(zones).toEqual([])
    expect(sides).toHaveLength(4)
    expectInside(draw(building, CHILLER))
  })
})

const ONE_ATMOSPHERE = 101.325

function expectInside({ sides, corners }: Picture): void {
  for (const [x, y] of [...sides.flatMap(({ line }) => line), ...corners.map((it) => it.at)]) {
    expect(x).toBeGreaterThanOrEqual(0)
    expect(x).toBeLessThanOrEqual(SIZE.width)
    expect(y).toBeGreaterThanOrEqual(0)
    expect(y).toBeLessThanOrEqual(SIZE.height)
  }
}

describe('the cycle of the chiller', () => {
  const picture = draw(at('running'), CHILLER)

  it('goes round through its four parts', () => {
    expect(picture.sides.map(({ change, part }) => [change, part])).toEqual([
      ['compressing', 'chiller-1/compressor'],
      ['condensing', 'chiller-1/condenser'],
      ['expanding', 'chiller-1/expansion-valve'],
      ['evaporating', 'chiller-1/evaporator'],
    ])
    picture.sides.forEach(({ line }, i) => {
      const next = picture.sides[(i + 1) % picture.sides.length]
      expect(line.at(-1)).toEqual(next?.line[0])
    })
    expectInside(picture)
  })

  it('has a corner where each change begins, in the state that the core calculated', () => {
    expect(picture.corners.map(({ corner }) => [corner.number, corner.id])).toEqual([
      [1, 'chiller-1/suction-gas'],
      [2, 'chiller-1/hot-gas'],
      [3, 'chiller-1/liquid'],
      [4, 'chiller-1/after-expansion-valve'],
    ])
    const [cold, hot, liquid, mixture] = picture.corners.map((it) => it.at)
    if (!cold || !hot || !liquid || !mixture) throw new Error('A corner is missing')
    // Higher pressure is further up, and more heat further to the right.
    expect(hot[1]).toBeLessThan(cold[1])
    expect(hot[0]).toBeGreaterThan(cold[0])
    expect(liquid[0]).toBeLessThan(hot[0])
    expect(mixture[0]).toBeCloseTo(liquid[0], 1)
    expect(mixture[1]).toBeGreaterThan(liquid[1])
  })

  it('has the values of the labels in 3D at its corners', () => {
    const building = at('running')
    const labels = new Map(sensorLabels(building, CHILLER).map(({ id, value }) => [id, value]))
    const [cold, hot, liquid, mixture] = picture.corners.map(({ corner }) => corner)
    expect(cold?.pressure).toBe(labels.get('evaporating-pressure'))
    expect(cold?.temperature).toBe(labels.get('suction-gas'))
    expect(hot?.pressure).toBe(labels.get('condensing-pressure'))
    expect(hot?.pressure).toBe('10.11 bar')
    expect(hot?.temperature).toBe(labels.get('hot-gas'))
    expect(liquid?.temperature).toBe(labels.get('liquid'))
    expect(mixture?.temperature).toBe(labels.get('evaporating'))
    // Without a sensor there, it is what was calculated, as a gauge would show it.
    expect(liquid?.pressure).toBe('10.05 bar')
  })

  it('grows on the same scale when the pressure behind the compressor rises', () => {
    const warmer = changed('running', (circuit) => ({
      ...circuit,
      places: circuit.places.map((it) =>
        it.pressure > 1000 ? { ...it, pressure: it.pressure * 1.6 } : it,
      ),
    }))
    const after = draw(warmer, CHILLER)
    expect(after.curve).toEqual(picture.curve)
    const heightOf = ({ corners }: Picture) => (corners[0]?.at[1] ?? 0) - (corners[1]?.at[1] ?? 0)
    expect(heightOf(after)).toBeGreaterThan(heightOf(picture) * 1.5)
  })

  it('is found once for each state of the core', () => {
    const building = at('running')
    expect(cyclesOf(building, CHILLER)).toBe(cyclesOf(building, CHILLER))
    expect(cyclesOf(building, 'evaporator-1')).toEqual([])
    expect(cyclesOf(building, 'buffer-tank-1')).toEqual([])
  })
})

describe('a cycle above the critical point', () => {
  const building = withCarbonDioxide()
  const picture = draw(building, CHILLER)

  it('passes over the curve, inside the diagram', () => {
    expect(picture.sides.map(({ change }) => change)).toEqual([
      'compressing',
      'condensing',
      'expanding',
      'evaporating',
    ])
    expectInside(picture)
    const top = Math.min(...picture.curve.map(([, y]) => y))
    const cooling = picture.sides[1]?.line ?? []
    expect(cooling.length).toBeGreaterThan(1)
    for (const [, y] of cooling) expect(y).toBeLessThan(top)
    // The evaporator is still under it.
    for (const [, y] of picture.sides[3]?.line ?? []) expect(y).toBeGreaterThan(top)
  })

  it('has a value at each corner', () => {
    const [, , behindCooler] = cornersOf(building, cyclesOf(building, CHILLER))
    expect(behindCooler?.place.phase).toBe('supercritical')
    expect(behindCooler?.pressure).toBe('98.69 bar')
  })

  it('has a wider scale when the pressure is as high as the table goes', () => {
    const highest = saturationOf('R744')?.highest ?? 0
    const higher = {
      ...building,
      refrigerant_circuits: (building.refrigerant_circuits ?? []).map((circuit) => ({
        ...circuit,
        places: circuit.places.map((it) =>
          it.pressure > 9000 ? { ...it, pressure: highest } : it,
        ),
      })),
    }
    expectInside(draw(higher, CHILLER))
  })
})

describe('the cycles of the refrigeration plant', () => {
  /** The recording has only the freezer room running, so the cold room gets some refrigerant too. */
  const both = changed('running', (circuit) => ({
    ...circuit,
    flows: circuit.flows.map((it) => {
      const { through } = it
      const isIt =
        through.type === 'part' &&
        (through.part === 'chilled-compressor' || through.equipment === 'evaporator-1')
      return isIt ? { ...it, flow: 5 } : it
    }),
  }))

  it('are one for each temperature, each through its own evaporator', () => {
    const cycles = cyclesOf(both, PLANT)
    expect(cycles.map(({ id, isRunning }) => [id, isRunning])).toEqual([
      [`${PLANT}/chilled-gas`, true],
      [`${PLANT}/frozen-gas`, true],
    ])
    expect(cycles.map((it) => it.sides.at(-1)?.part)).toEqual([
      'evaporator-1/coil',
      'evaporator-2/coil',
    ])
    expect(statesInWords(cycles)).toEqual(['Chilled: running', 'Frozen: running'])
    const { sides, corners } = draw(both, PLANT)
    expect(sides).toHaveLength(8)
    // Both have the corners at the high pressure.
    expect(corners.map(({ corner }) => corner.id)).toEqual([
      `${PLANT}/chilled-gas`,
      `${PLANT}/hot-gas`,
      `${PLANT}/liquid`,
      'evaporator-1/behind-valve',
      `${PLANT}/frozen-gas`,
      'evaporator-2/behind-valve',
    ])
    expect(corners.map(({ corner }) => corner.name)).toEqual([
      'Before the compressor, chilled',
      'Behind the compressor',
      'Before the valve',
      'Behind the valve, chilled',
      'Before the compressor, frozen',
      'Behind the valve, frozen',
    ])
  })

  it('has the freezer colder than the cold room', () => {
    const [chilled, , , , frozen] = draw(both, PLANT).corners
    expect(frozen?.at[1]).toBeGreaterThan(chilled?.at[1] ?? Infinity)
  })

  it('writes no value on top of another one', () => {
    const close = {
      ...both,
      refrigerant_circuits: both.refrigerant_circuits.map((circuit) => ({
        ...circuit,
        places: circuit.places.map((it) => (it.pressure < 300 ? { ...it, pressure: 200 } : it)),
      })),
    }
    const { corners } = draw(close, PLANT)
    for (const change of ['compressing', 'evaporating']) {
      const [one, two] = corners
        .filter(({ corner }) => corner.change === change)
        .map(({ at, value }) => at[1] + value[1])
      expect(Math.abs((one ?? 0) - (two ?? 0))).toBeGreaterThan(11)
    }
  })

  it('draws only the one that runs', () => {
    const building = at('running')
    const { sides, corners } = draw(building, PLANT)
    expect(sides.map(({ part }) => part)).toEqual([
      `${PLANT}/frozen-compressor`,
      `${PLANT}/condenser`,
      'evaporator-2/expansion-valve',
      'evaporator-2/coil',
    ])
    expect(corners.filter(({ corner }) => corner.isResting).map(({ corner }) => corner.id)).toEqual(
      [`${PLANT}/chilled-gas`, 'evaporator-1/behind-valve'],
    )
    expect(statesInWords(cyclesOf(building, PLANT))[0]).toMatch(/^Chilled: resting/)
  })
})

describe('a circuit that has stopped', () => {
  it('is drawn as resting, and not as a cycle', () => {
    const building = at('stopped')
    const { sides, corners, curve } = draw(building, CHILLER)
    expect(sides).toEqual([])
    expect(curve.length).toBeGreaterThan(10)
    expect(corners).toHaveLength(4)
    expect(corners.every(({ corner }) => corner.isResting)).toBe(true)
    expect(statesInWords(cyclesOf(building, CHILLER))).toEqual([
      expect.stringMatching(/^Resting\. /) as string,
    ])
  })

  it('says nothing of the sort while it runs', () => {
    expect(statesInWords(cyclesOf(at('running'), CHILLER))).toEqual([])
  })
})

describe('pointing at a part', () => {
  const [cycle] = cyclesOf(at('running'), CHILLER)

  it('finds the side of the cycle that it belongs to, with all that flows there', () => {
    if (!cycle) throw new Error('The chiller has no cycle')
    expect(sideWith(cycle, 'chiller-1/receiver')?.part).toBe('chiller-1/condenser')
    expect(sideWith(cycle, 'chiller-1/compressor')?.flows).toEqual([
      'chiller-1/compressor/refrigerant',
    ])
    expect(sideWith(cycle, 'chiller-1/cold-water-pump')).toBeUndefined()
    expect(sideWith(cycle, null)).toBeUndefined()
  })

  it('ends when something else is selected', () => {
    const view = new View()
    let told = 0
    view.subscribe(() => told++)
    view.selected = { kind: 'equipment', id: CHILLER }
    view.pointedPart = 'chiller-1/compressor'
    view.pointedPart = 'chiller-1/compressor'
    expect(view.pointedPart).toBe('chiller-1/compressor')
    expect(told).toBe(2)
    view.selected = { kind: 'equipment', id: PLANT }
    expect(view.pointedPart).toBeNull()
  })
})

describe('how far to trust it', () => {
  /** The largest difference in the table, found without the code of the app. */
  const inFile = (what: string): string => {
    const found = new RegExp(`^\\| ${what} \\| ([0-9.]+%) \\|`, 'm').exec(deviations)?.[1]
    if (!found) throw new Error(`There is no row for ${what}`)
    return found
  }

  it('has the numbers of validation/deviations.md, and no others', () => {
    const numbers = accuracyInWords().match(/[0-9.]+%/g)
    expect(numbers).toEqual(
      ['Chiller, electricity', 'Chiller, cooling', 'Frosted coil, heat'].map(inFile),
    )
    expect(accuracyInWords()).toContain('Defrost is not validated')
    expect(deviations).toMatch(/^\| Defrost \| – \| \*\*Not validated\*\*/m)
  })

  it('follows a change in that file', () => {
    const changed = deviations.replace(
      `| Chiller, cooling | ${inFile('Chiller, cooling')} |`,
      '| Chiller, cooling | 3.1% |',
    )
    expect(accuracyInWords(changed)).toContain('3.1% in its cooling')
  })

  it('refuses a file without the numbers', () => {
    expect(() => accuracyInWords('# Deviations')).toThrow('Chiller, electricity')
  })
})

it('finds a place on a line by the share of its length', () => {
  const line = [
    [0, 0],
    [10, 0],
    [10, 30],
  ] as const
  expect(pointOn(line, 0)).toEqual([0, 0])
  expect(pointOn(line, 0.25)).toEqual([10, 0])
  expect(pointOn(line, 0.5)).toEqual([10, 10])
  expect(pointOn(line, 1)).toEqual([10, 30])
  expect(pointOn([], 0.5)).toBeUndefined()
})

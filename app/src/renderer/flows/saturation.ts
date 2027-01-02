// For the tests of the panel, which are checked without the types of a browser.
/// <reference types="vite/types/importMeta.d.ts" />

/** What the diagram needs of a table in core/data/refrigerants. The units are Pa, °C and J/kg. */
export interface RefrigerantTable {
  readonly designation: string
  readonly critical: { readonly pressure: number }
  /** The lowest first. */
  readonly pressures: readonly number[]
  readonly liquid: {
    /** Of the liquid that is about to boil at each pressure. */
    readonly near_enthalpy: readonly number[]
    /** At each pressure, the temperature of the liquid that is about to boil comes first. */
    readonly temperature: readonly (readonly number[])[]
    /** In m³/kg, in the same order. */
    readonly volume: readonly (readonly number[])[]
  }
  /** Of the gas that is about to condense at each pressure. */
  readonly gas: {
    readonly near_enthalpy: readonly number[]
    readonly volume: readonly (readonly number[])[]
  }
}

/** The refrigerant at one pressure in kPa and one enthalpy in kJ/kg, as in the state of the core. */
export interface Spot {
  readonly pressure: number
  readonly enthalpy: number
}

/** Where liquid begins to boil, and gas to condense. Both ends meet in the critical point. */
export interface SaturationCurve {
  /** The lowest pressure first. The last one is the critical point. */
  readonly liquid: readonly (Spot & { readonly temperature: number })[]
  /** The lowest pressure first. The critical point is not in it. */
  readonly gas: readonly Spot[]
  readonly critical: Spot
  /** The highest pressure in the table, in kPa. */
  readonly highest: number
}

const tables = Object.values(
  import.meta.glob<RefrigerantTable>('../../../../core/data/refrigerants/*.json', {
    eager: true,
    import: 'default',
  }),
)

const known = new Map<string, SaturationCurve>()
const tableOf = (designation: string) => tables.find((it) => it.designation === designation)

/** The curve of a refrigerant, such as `R290`. `undefined` when there is no table for it. */
export function saturationOf(designation: string): SaturationCurve | undefined {
  const before = known.get(designation)
  if (before) return before
  const table = tableOf(designation)
  if (!table) return undefined
  const curve = curveOf(table)
  known.set(designation, curve)
  return curve
}

export function curveOf({ pressures, critical, liquid, gas }: RefrigerantTable): SaturationCurve {
  // The table goes on above the critical point, where liquid and gas are one.
  const first = pressures.findIndex((it) => it >= critical.pressure)
  const below = pressures.slice(0, first === -1 ? undefined : first)
  const top = first === -1 ? pressures.length - 1 : first
  const spot = (pressure: number, enthalpy = 0): Spot => ({
    pressure: pressure / 1000,
    enthalpy: enthalpy / 1000,
  })
  const peak = spot(critical.pressure, liquid.near_enthalpy[top])
  const temperatureAt = (row: number) => liquid.temperature[row]?.[0] ?? 0
  return {
    liquid: [
      ...below.map((it, i) => ({
        ...spot(it, liquid.near_enthalpy[i]),
        temperature: temperatureAt(i),
      })),
      { ...peak, temperature: temperatureAt(top) },
    ],
    gas: below.map((it, i) => spot(it, gas.near_enthalpy[i])),
    critical: peak,
    highest: (pressures.at(-1) ?? critical.pressure) / 1000,
  }
}

/** As warm as a machine outdoors ever gets, in °C. */
const WARMEST_OUTDOORS = 50

/**
 * Whether a refrigerant comes above its critical point on a hot day, as carbon dioxide does. Others, such
 * as propane, never do.
 */
export function canPassCriticalPoint(designation: string): boolean {
  const top = saturationOf(designation)?.liquid.at(-1)?.temperature
  return top !== undefined && top < WARMEST_OUTDOORS
}

/** At how many °C a refrigerant boils at a pressure in kPa. `undefined` above its critical point. */
export function boilsAt(designation: string, pressure: number): number | undefined {
  const liquid = saturationOf(designation)?.liquid ?? []
  const next = liquid.findIndex((it) => it.pressure >= pressure)
  const [below, above] = [liquid[next - 1], liquid[next]]
  if (!below || !above) return undefined
  // The temperature goes evenly with the logarithm of the pressure.
  const share = Math.log(pressure / below.pressure) / Math.log(above.pressure / below.pressure)
  return below.temperature + (above.temperature - below.temperature) * share
}

/** How much of a tank is liquid, when this share of the mass in it is gas. The pressure is in kPa. */
export function liquidShareOf(
  designation: string,
  pressure: number,
  gas: number,
): number | undefined {
  const table = tableOf(designation)
  const row = table?.pressures.findIndex((it) => it >= pressure * 1000) ?? -1
  const [small, large] = [table?.liquid.volume[row]?.[0], table?.gas.volume[row]?.[0]]
  if (small === undefined || large === undefined) return undefined
  const [liquid, rest] = [(1 - gas) * small, gas * large]
  return liquid / (liquid + rest)
}

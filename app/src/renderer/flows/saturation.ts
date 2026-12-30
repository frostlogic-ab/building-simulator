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
  }
  /** Of the gas that is about to condense at each pressure. */
  readonly gas: { readonly near_enthalpy: readonly number[] }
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

/** The curve of a refrigerant, such as `R290`. `undefined` when there is no table for it. */
export function saturationOf(designation: string): SaturationCurve | undefined {
  const before = known.get(designation)
  if (before) return before
  const table = tables.find((it) => it.designation === designation)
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

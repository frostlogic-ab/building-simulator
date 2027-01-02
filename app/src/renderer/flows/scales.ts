import { Color } from 'three/webgpu'

export type ScaleName = 'air' | 'water' | 'room'

export interface Scale {
  /** What the legend shows, in °C. Outside of it the colours go on. */
  readonly from: number
  readonly to: number
  readonly stops: readonly (readonly [celsius: number, colour: Color])[]
}

const scale = (from: number, to: number, stops: readonly (readonly [number, string])[]): Scale => ({
  from,
  to,
  stops: stops.map(([celsius, colour]) => [celsius, new Color(colour)]),
})

/**
 * The colour of each temperature: from blue over a pale middle to red, as in the 3D design. The
 * colours are chosen so that they differ in brightness too, and can be told apart with the common
 * forms of colour blindness. A test simulates those.
 */
export const SCALES: Readonly<Record<ScaleName, Scale>> = {
  air: scale(-10, 26, [
    [-20, '#1b3fe0'],
    [-8, '#2f74ff'],
    [6, '#45b4ff'],
    [15, '#98dcf4'],
    [19.5, '#fff0cf'],
    [23, '#ffa24a'],
    [30, '#ef3d24'],
  ]),
  water: scale(20, 95, [
    [4, '#2466ff'],
    [12, '#2f9bff'],
    [18, '#7fd9ff'],
    [25, '#fff0c4'],
    [36, '#ffb050'],
    [50, '#ff6e2a'],
    [70, '#dc2f26'],
    [95, '#93124f'],
  ]),
  room: scale(0, 26, [
    [-20, '#3a35e0'],
    [0, '#2b62f5'],
    [10, '#2f98ff'],
    [15, '#46c4f2'],
    [18, '#9be8bd'],
    [21, '#ffe27a'],
    [23.5, '#ff943a'],
    [28, '#e5301f'],
  ]),
}

/**
 * The colour of goods by how much warmer they are than their limit, in K: blue when they are safe, pale
 * yellow close to it, and dark red above it. It has no place for a temperature alone, because milk at
 * 5 °C is well and fish at 5 °C is not.
 */
export const GOODS: Scale = scale(-6, 4, [
  [-6, '#3a86ff'],
  [-3, '#9ad4ff'],
  [-1, '#fff1b8'],
  [0, '#ffb02e'],
  [0.5, '#e8481c'],
  [4, '#a3121a'],
])

/** The pulses of electricity. They have one colour, because they tell no temperature. */
export const PULSES = '#ffd84a'

/** The colour of a temperature. It is written to `out`. */
export const colourOf = (name: ScaleName, celsius: number, out = new Color()): Color =>
  colourIn(SCALES[name], celsius, out)

/** The colour of goods that are this much warmer than they may be, in K. It is written to `out`. */
export const colourOfGoods = (over: number, out = new Color()): Color => colourIn(GOODS, over, out)

function colourIn({ stops }: Scale, celsius: number, out: Color): Color {
  const next = stops.findIndex(([at]) => at >= celsius)
  const [above, warmer] = stops[next] ?? stops[stops.length - 1] ?? [0, out]
  const [below, colder] = next === -1 ? [above, warmer] : (stops[next - 1] ?? [above, warmer])
  if (above === below) return out.copy(warmer)
  return out.lerpColors(colder, warmer, (celsius - below) / (above - below))
}

export const cssColour = (name: ScaleName, celsius: number): string =>
  `#${colourOf(name, celsius).getHexString()}`

const STEPS = 24

/** The part of the scale that the legend shows, from left to right. */
export const cssGradient = (
  name: ScaleName,
  shown: Pick<Scale, 'from' | 'to'> = SCALES[name],
): string => gradient(SCALES[name], shown)

/** The same for goods, from far below their limit to well above it. */
export const cssGoodsGradient = (): string => gradient(GOODS, GOODS)

function gradient(scale: Scale, { from, to }: Pick<Scale, 'from' | 'to'>): string {
  const colours = Array.from(
    { length: STEPS + 1 },
    (_, i) => `#${colourIn(scale, from + ((to - from) * i) / STEPS, new Color()).getHexString()}`,
  )
  return `linear-gradient(90deg, ${colours.join(', ')})`
}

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

/** The pulses of electricity. They have one colour, because they tell no temperature. */
export const PULSES = '#ffd84a'

/** The colour of a temperature. It is written to `out`. */
export function colourOf(name: ScaleName, celsius: number, out = new Color()): Color {
  const { stops } = SCALES[name]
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
export function cssGradient(
  name: ScaleName,
  { from, to }: Pick<Scale, 'from' | 'to'> = SCALES[name],
): string {
  const colours = Array.from({ length: STEPS + 1 }, (_, i) =>
    cssColour(name, from + ((to - from) * i) / STEPS),
  )
  return `linear-gradient(90deg, ${colours.join(', ')})`
}

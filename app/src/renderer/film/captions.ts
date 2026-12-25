import type { Building } from '../state/building'
import { decimalsOf, NOTHING } from '../ui/details/words'
import { formatNumber, formatTemperature } from '../ui/format'
import { roomTemperature } from '../ui/systems'
import { timeInWords } from '../ui/time'

/** A piece of a caption. */
export interface Piece {
  readonly text: string
  readonly isBold: boolean
}

/** What can be in braces besides a point. */
const OTHERS = new Map<string, (building: Building) => string>([
  ['time', ({ time }) => time.slice(11, 16)],
  [
    'rooms',
    (building) => {
      const celsius = roomTemperature(building)
      return celsius === undefined ? NOTHING : formatTemperature(celsius)
    },
  ],
])

/**
 * The text of a caption with the values of the building now. `{outdoor/temperature}` stands for the
 * value of that point, `{ahu-1/air-flow:1}` for the same with one decimal, `{time}` for the time and
 * `{rooms}` for the mean temperature of the rooms. What is between `**` is bold.
 */
export function captionNow(text: string, building: Building): Piece[] {
  const filled = text.replace(/\{([^{}:]+)(?::(\d))?\}/g, (_, name: string, decimals?: string) =>
    valueOf(name, decimals === undefined ? undefined : Number(decimals), building),
  )
  return filled
    .split('**')
    .map((piece, index) => ({ text: piece, isBold: index % 2 === 1 }))
    .filter((piece) => piece.text !== '')
}

/** What is true, as everything in the 3D view. Only what nothing in the physics has is measured. */
function valueOf(name: string, decimals: number | undefined, building: Building): string {
  const other = OTHERS.get(name)
  if (other) return other(building)
  const values = building.points.get(name)
  const value = values?.true_value ?? values?.measured ?? values?.commanded
  if (value === undefined) return NOTHING
  if (typeof value === 'boolean') return value ? 'on' : 'off'
  const range = building.model.points.find(({ id }) => id === name)?.range
  return `${formatNumber(value, decimals ?? decimalsOf(range))} ${range?.unit ?? ''}`.trimEnd()
}

/** What the label in the corner says. */
export interface SpeedLabel {
  /** For example `60×`. */
  readonly speed: string
  readonly time: string
}

/**
 * The label for time that runs faster than in reality. It has the true speed, which is lower than
 * the chosen one when the computer cannot keep up. `speed` is that of the shot: a picture that is
 * paused in it is still one of a time-lapse. In real time there is no label.
 */
export function speedLabel(building: Building, speed: number): SpeedLabel | null {
  const { chosen = speed, trueSpeed, slower, clock } = timeInWords(building)
  if (chosen <= 1) return null
  return { speed: slower ? trueSpeed : `${formatNumber(chosen)}×`, time: clock }
}

import { box, cylinder, Parts, roundedBox } from '../../scene/geometry'
import { type MakePart, stillPart } from './part'
import { ALONG_Z, count } from './shapes'

/** How far above the middle its screen and its lamps are, as shares of its height. */
export const CABINET = { screen: 0.27, lamps: 0.097 } as const

/** A cabinet on the floor with the electricity and the controller of a large machine, and its screen. */
export const makeControlCabinet: MakePart = ({ room }, materials) => {
  const { length: wide, height: high, width: deep } = room
  const front = deep / 2
  const parts = new Parts()
  parts.add('casing', roundedBox(wide, high, deep - 0.02, 0.02), [0, 0, -0.01])
  // Two doors, with a joint around each of them
  const doors = [
    { y: high * 0.12, high: high * 0.7 },
    { y: -high * 0.37, high: high * 0.22 },
  ]
  for (const door of doors) {
    parts.add('dark', box(wide - 0.05, door.high + 0.012, 0.006), [0, door.y, front - 0.01])
    parts.add('casing', roundedBox(wide - 0.062, door.high, 0.014, 0.006), [
      0,
      door.y,
      front - 0.006,
    ])
  }
  for (const i of count(7)) {
    const at = [0, -high * 0.37 + (i - 3) * 0.028, front + 0.001] as const
    parts.add('dark', box(wide * 0.5, 0.008, 0.004), at)
  }
  parts.add('black', cylinder(0.014, 0.01, 20), [wide * 0.42, 0, front + 0.003], ALONG_Z)

  const [screen, tall] = [wide * 0.5, wide * 0.34]
  const y = high * CABINET.screen
  parts.add('black', roundedBox(screen + 0.04, tall + 0.04, 0.016, 0.008), [0, y, front + 0.006])
  parts.add('screen', box(screen, tall, 0.002), [0, y, front + 0.0148])
  // What is on it: a heading, the circuit as a round of pipes, and some lines with values
  const on = front + 0.0164
  parts.add('dark', box(screen, tall * 0.11, 0.0006), [0, y + tall * 0.44, on])
  const [left, half, up] = [-screen * 0.22, screen * 0.19, tall * 0.24]
  const middle = y - tall * 0.04
  for (const side of [-1, 1]) {
    const [flat, upright] = [side > 0 ? 'red' : 'blue', side > 0 ? 'blue' : 'red'] as const
    parts.add(flat, box(2 * half, 0.006, 0.0006), [left, middle + side * up, on])
    parts.add(upright, box(0.006, 2 * up, 0.0006), [left + side * half, middle, on])
    parts.add('white', cylinder(0.016, 0.0008, 24), [left + side * half, middle, on], ALONG_Z)
  }
  for (const [i, share] of [0.3, 0.24, 0.27, 0.2].entries()) {
    const long = screen * share
    const at = [screen * 0.1 + long / 2, y + tall * (0.2 - i * 0.14), on] as const
    parts.add('dark', box(long, 0.009, 0.0006), at)
  }

  // The main switch: red on yellow, so that everyone finds it
  const [x, low] = [-wide * 0.33, high * CABINET.lamps]
  parts.add('ochre', roundedBox(0.1, 0.1, 0.006, 0.002), [x, low, front + 0.004])
  parts.add('red', cylinder(0.035, 0.018, 32), [x, low, front + 0.012], ALONG_Z)
  parts.add('red', roundedBox(0.018, 0.068, 0.02, 0.005), [x, low, front + 0.026])
  return stillPart(parts.build(materials), room)
}

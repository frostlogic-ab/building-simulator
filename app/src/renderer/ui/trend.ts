import { html, svg } from './dom'
import { formatTemperature } from './format'

const LEFT = 26
const RIGHT = 8
const TOP = 8
const BOTTOM = 16
/** The scale never shows less than this many degrees, so that noise does not look like news. */
const SMALLEST_RANGE = 4
/** How far one press on an arrow key goes, in pixels. */
const KEY_STEP = 12
const HOUR = 3600
/** How far back it goes: 24 hours. */
const SPAN = 24 * HOUR

interface Sample {
  readonly seconds: number
  readonly value: number
}

interface Options {
  /** How a value is written. */
  readonly format?: (value: number) => string
  /** The line is broken where there is nothing for longer than this, in seconds. */
  readonly longestGap?: number
}

export interface Trend {
  readonly element: HTMLElement
  /** Draws the history again after it has changed. */
  readonly draw: () => void
}

/**
 * Draws values over the last 24 simulated hours, the oldest first. They are temperatures unless
 * `format` says otherwise. `startOfDay` gives when the time of the samples began, in seconds after
 * midnight.
 */
export function createTrend(
  history: { readonly samples: readonly Sample[] },
  label: string,
  startOfDay: () => number,
  { format = formatTemperature, longestGap = Infinity }: Options = {},
): Trend {
  const grid = svg('g', { class: 'grid' })
  const line = svg('path', { class: 'line' })
  const cross = svg('line', { class: 'cross' })
  const dot = svg('circle', { class: 'dot', r: '4' })
  const picture = svg(
    'svg',
    { role: 'img', tabindex: '0', 'aria-label': label },
    grid,
    line,
    cross,
    dot,
  )
  const tip = html('div', { class: 'tip' })
  // Reads the tip out to those who move through the trend with the arrow keys. It is apart from the
  // tip, which also changes with each new sample.
  const spoken = html('div', { class: 'visually-hidden', role: 'status' })
  const element = html('div', { class: 'trend' }, picture, tip, spoken)

  /** Where the user points, in pixels from the left. */
  let pointer: number | undefined

  function draw(): void {
    const { clientWidth: width, clientHeight: height } = element
    const { samples } = history
    const latest = samples.at(-1)
    if (!latest || width <= LEFT + RIGHT || height <= TOP + BOTTOM) return
    picture.setAttribute('viewBox', `0 0 ${String(width)} ${String(height)}`)

    const values = samples.map(({ value }) => value)
    const lowest = Math.min(...values)
    const highest = Math.max(...values)
    const middle = (lowest + highest) / 2
    const range = Math.max(highest - lowest, SMALLEST_RANGE) * 1.12
    const start = latest.seconds - SPAN
    const x = (seconds: number) => LEFT + ((seconds - start) / SPAN) * (width - LEFT - RIGHT)
    const y = (value: number) =>
      TOP + ((middle + range / 2 - value) / range) * (height - TOP - BOTTOM)

    grid.replaceChildren(
      ...roundNumbers(middle - range / 2, middle + range / 2).flatMap((value) => [
        svg('line', {
          x1: String(LEFT),
          x2: String(width - RIGHT),
          y1: String(y(value)),
          y2: String(y(value)),
        }),
        svg(
          'text',
          { x: String(LEFT - 5), y: String(y(value) + 3.5), 'text-anchor': 'end' },
          String(value).replace('-', '−'),
        ),
      ]),
      ...hours(start + startOfDay(), width < 300 ? 6 : 4).flatMap((time) => {
        const at = x(time - startOfDay())
        if (at < LEFT + 14 || at > width - RIGHT - 14) return []
        const position = { x: String(at), y: String(height - 3), 'text-anchor': 'middle' }
        return [svg('text', position, timeOfDay(time))]
      }),
    )
    const corners = samples.map(({ seconds, value }, index) => {
      const isBroken = seconds - (samples[index - 1]?.seconds ?? -Infinity) > longestGap
      return `${index === 0 || isBroken ? 'M' : 'L'}${x(seconds).toFixed(1)} ${y(value).toFixed(1)}`
    })
    line.setAttribute('d', corners.join(''))

    const target = pointer
    const shown =
      target === undefined
        ? latest
        : samples.reduce((best, sample) =>
            Math.abs(x(sample.seconds) - target) < Math.abs(x(best.seconds) - target)
              ? sample
              : best,
          )
    const at = x(shown.seconds)
    dot.setAttribute('cx', String(at))
    dot.setAttribute('cy', String(y(shown.value)))
    cross.setAttribute('x1', String(at))
    cross.setAttribute('x2', String(at))
    cross.setAttribute('y1', String(TOP))
    cross.setAttribute('y2', String(height - BOTTOM))
    cross.classList.toggle('shown', pointer !== undefined)
    if (pointer === undefined) tip.replaceChildren()
    else showTip(shown, at, width)
  }

  function showTip({ seconds, value }: Sample, at: number, width: number): void {
    tip.replaceChildren(html('b', {}, timeOfDay(seconds + startOfDay())), ` ${format(value)}`)
    const left = Math.min(Math.max(at - tip.offsetWidth / 2, 0), width - tip.offsetWidth)
    tip.style.left = `${String(left)}px`
  }

  function point(at: number | undefined): void {
    pointer = at
    draw()
  }

  element.addEventListener('pointermove', ({ clientX }) => {
    point(clientX - element.getBoundingClientRect().left)
  })
  element.addEventListener('pointerleave', () => {
    point(undefined)
  })
  picture.addEventListener('blur', () => {
    point(undefined)
    spoken.textContent = ''
  })
  picture.addEventListener('keydown', (event) => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
    event.preventDefault()
    const end = element.clientWidth - RIGHT
    const next = (pointer ?? end) + (event.key === 'ArrowLeft' ? -KEY_STEP : KEY_STEP)
    point(Math.min(Math.max(next, LEFT), end))
    spoken.textContent = tip.textContent
  })
  new ResizeObserver(draw).observe(element)

  return { element, draw }
}

/** Round numbers between the two, about `most` at the most. */
export function roundNumbers(from: number, to: number, most = 3.5): number[] {
  const step = [1, 2, 5, 10, 20, 50, 100, 200, 500].find((it) => (to - from) / it <= most) ?? 1000
  const numbers: number[] = []
  for (let it = Math.ceil(from / step) * step; it <= to; it += step) numbers.push(it)
  return numbers
}

/** Every full hour that can be divided by `every`, in the 24 hours from `start` in seconds. */
export function hours(start: number, every: number): number[] {
  const times: number[] = []
  const step = every * HOUR
  for (let it = Math.ceil(start / step) * step; it <= start + SPAN; it += step) times.push(it)
  return times
}

export function timeOfDay(seconds: number): string {
  const minutes = Math.floor((((seconds % SPAN) + SPAN) % SPAN) / 60)
  const two = (value: number) => String(value).padStart(2, '0')
  return `${two(Math.floor(minutes / 60))}:${two(minutes % 60)}`
}

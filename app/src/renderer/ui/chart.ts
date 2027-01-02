import { SPAN, type Sample } from '../state/history'
import { html, svg } from './dom'
import { formatNumber } from './format'
import { hours, roundNumbers, timeOfDay } from './trend'
import './chart.css'

const LEFT = 30
const RIGHT = 8
const TOP = 8
const BOTTOM = 16
/** How far one press on an arrow key goes, in pixels. */
const KEY_STEP = 12

/** The scale never shows less than this, so that noise does not look like news. */
const SMALLEST_RANGE: Partial<Record<string, number>> = { '°C': 4, '%': 20, kW: 1 }

export interface Series {
  readonly name: string
  /** What it shows, the oldest first. */
  readonly samples: () => readonly Sample[]
  /** A dashed line is for what is asked for. */
  readonly dashed: boolean
  /** The air beside the goods in it has a cold colour. */
  readonly isCold?: boolean
}

/** The class of a line, in the chart and beside its name. */
export const lookOfLine = ({ dashed, isCold }: Pick<Series, 'dashed' | 'isCold'>): string =>
  dashed ? 'dashed' : isCold ? 'cold' : 'solid'

export interface ChartOptions {
  /** What the chart shows, for those who cannot see it. */
  readonly label: string
  readonly unit: string
  readonly decimals: number
  /** When the run began, in seconds after midnight. */
  readonly startOfDay: () => number
}

export interface Chart {
  readonly element: HTMLElement
  /** Draws the lines again after they have changed. */
  readonly draw: () => void
}

/**
 * A small chart of the last 24 simulated hours, with a line for each of `series`. The mouse or the
 * arrow keys show the values at one time.
 */
export function createChart(series: readonly Series[], options: ChartOptions): Chart {
  const { label, unit, decimals, startOfDay } = options
  const grid = svg('g', { class: 'grid' })
  const cross = svg('line', { class: 'cross' })
  const lines = series.map(({ name, samples, ...it }) => {
    const look = lookOfLine(it)
    return {
      name,
      samples,
      look,
      path: svg('path', { class: `line ${look}` }),
      dot: svg('circle', { class: `dot ${look}`, r: '4' }),
    }
  })
  const picture = svg(
    'svg',
    { role: 'img', tabindex: '0', 'aria-label': label },
    grid,
    ...lines.map(({ path }) => path),
    cross,
    ...lines.map(({ dot }) => dot),
  )
  const tip = html('div', { class: 'tip' })
  // Reads the tip out to those who move through the chart with the arrow keys.
  const spoken = html('div', { class: 'visually-hidden', role: 'status' })
  const element = html('div', { class: 'chart' }, picture, tip, spoken)

  /** Where the user points, in pixels from the left. */
  let pointer: number | undefined

  function draw(): void {
    const { clientWidth: width, clientHeight: height } = element
    const drawn = lines.map((line) => ({ ...line, samples: line.samples() }))
    const latest = Math.max(...drawn.map(({ samples }) => samples.at(-1)?.seconds ?? 0))
    const values = drawn.flatMap(({ samples }) => samples.map(({ value }) => value))
    if (values.length === 0 || width <= LEFT + RIGHT || height <= TOP + BOTTOM) return
    picture.setAttribute('viewBox', `0 0 ${String(width)} ${String(height)}`)

    const lowest = Math.min(...values)
    const highest = Math.max(...values)
    const middle = (lowest + highest) / 2
    const least = SMALLEST_RANGE[unit] ?? Math.max(Math.abs(middle) * 0.1, 0.1)
    const range = Math.max(highest - lowest, least) * 1.12
    const start = latest - SPAN
    const x = (seconds: number) => LEFT + ((seconds - start) / SPAN) * (width - LEFT - RIGHT)
    const y = (value: number) =>
      TOP + ((middle + range / 2 - value) / range) * (height - TOP - BOTTOM)

    grid.replaceChildren(
      ...roundNumbers(middle - range / 2, middle + range / 2, 5).flatMap((value) => [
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
      ...hours(start + startOfDay(), 6).flatMap((time) => {
        const at = x(time - startOfDay())
        if (at < LEFT + 14 || at > width - RIGHT - 14) return []
        const position = { x: String(at), y: String(height - 3), 'text-anchor': 'middle' }
        return [svg('text', position, timeOfDay(time))]
      }),
    )

    // Without a pointer, the dots are on the newest values.
    const target = pointer ?? width
    const shown = drawn.flatMap(({ name, look, samples, path, dot }) => {
      const corners = samples.map(
        ({ seconds, value }) => `${x(seconds).toFixed(1)} ${y(value).toFixed(1)}`,
      )
      path.setAttribute('d', corners.length > 0 ? `M${corners.join('L')}` : '')
      const sample = nearest(samples, (seconds) => Math.abs(x(seconds) - target))
      if (!sample) return []
      dot.setAttribute('cx', String(x(sample.seconds)))
      dot.setAttribute('cy', String(y(sample.value)))
      return [{ name, look, sample }]
    })
    const [first] = shown
    if (!first) return
    const at = x(first.sample.seconds)
    cross.setAttribute('x1', String(at))
    cross.setAttribute('x2', String(at))
    cross.setAttribute('y1', String(TOP))
    cross.setAttribute('y2', String(height - BOTTOM))
    element.classList.toggle('pointed', pointer !== undefined)
    if (pointer === undefined) {
      tip.replaceChildren()
      return
    }
    tip.replaceChildren(
      html('b', {}, timeOfDay(first.sample.seconds + startOfDay())),
      ...shown.map(({ name, look, sample }) =>
        html(
          'span',
          {},
          ' ',
          html('i', { class: `key ${look}` }),
          `${name} `,
          html('em', {}, `${formatNumber(sample.value, decimals)} ${unit}`),
        ),
      ),
    )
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

function nearest(
  samples: readonly Sample[],
  distance: (seconds: number) => number,
): Sample | undefined {
  let best = samples[0]
  for (const sample of samples) {
    if (best && distance(sample.seconds) <= distance(best.seconds)) best = sample
  }
  return best
}

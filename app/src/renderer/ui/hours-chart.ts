import { html, svg } from './dom'
import { formatNumber } from './format'
import { roundNumbers, timeOfDay } from './trend'
import './chart.css'

const LEFT = 30
const RIGHT = 8
const TOP = 8
const BOTTOM = 16
const HOUR = 3600
const HOURS = 24
/** Between two bars, and the most that a bar is wide, in pixels. */
const [GAP, WIDEST] = [2, 24]
const ROUND = 4
/** The scale never shows less than this, so that a dripping tap does not look like a flood. */
const SMALLEST = 10

export interface Bar {
  /** When its hour began, in seconds after a midnight. */
  readonly from: number
  readonly value: number
}

export interface HoursChart {
  readonly element: HTMLElement
  /** Shows these hours in place of those before, the newest one last. */
  readonly draw: (bars: readonly Bar[]) => void
}

/** A bar for each of the last 24 hours. The mouse or the arrow keys show the value of one. */
export function createHoursChart(label: string, unit: string): HoursChart {
  const grid = svg('g', { class: 'grid' })
  const columns = svg('g', { class: 'bars' })
  const picture = svg('svg', { role: 'img', tabindex: '0', 'aria-label': label }, grid, columns)
  const tip = html('div', { class: 'tip' })
  // Reads the tip out to those who move through the chart with the arrow keys.
  const spoken = html('div', { class: 'visually-hidden', role: 'status' })
  const element = html('div', { class: 'chart hours' }, picture, tip, spoken)
  let shown: readonly Bar[] = []
  /** The hour that the user points at. */
  let pointed: number | undefined

  /** What of the picture each hour has, from the left. */
  function places() {
    const newest = shown.at(-1)?.from ?? 0
    const wide = (element.clientWidth - LEFT - RIGHT) / HOURS
    return { oldest: newest - (HOURS - 1) * HOUR, wide }
  }

  function draw(): void {
    const { clientWidth: width, clientHeight: height } = element
    if (width <= LEFT + RIGHT || height <= TOP + BOTTOM) return
    picture.setAttribute('viewBox', `0 0 ${String(width)} ${String(height)}`)
    const { oldest, wide } = places()
    const highest = Math.max(SMALLEST, ...shown.map(({ value }) => value)) * 1.08
    const ground = height - BOTTOM
    const x = (from: number) => LEFT + ((from - oldest) / HOUR) * wide
    const y = (value: number) => ground - (value / highest) * (ground - TOP)

    grid.replaceChildren(
      ...roundNumbers(0, highest, 4).flatMap((value) => [
        svg('line', {
          x1: String(LEFT),
          x2: String(width - RIGHT),
          y1: String(y(value)),
          y2: String(y(value)),
        }),
        svg(
          'text',
          { x: String(LEFT - 5), y: String(y(value) + 3.5), 'text-anchor': 'end' },
          String(value),
        ),
      ]),
      ...Array.from({ length: HOURS }, (_, i) => oldest + i * HOUR).flatMap((from) => {
        const at = x(from)
        if ((from / HOUR) % 6 !== 0 || at < LEFT + 14 || at > width - RIGHT - 14) return []
        const position = { x: String(at), y: String(height - 3), 'text-anchor': 'middle' }
        return [svg('text', position, timeOfDay(from))]
      }),
    )

    const thick = Math.min(WIDEST, wide - GAP)
    columns.replaceChildren(
      ...shown.flatMap(({ from, value }) => {
        const [left, top] = [x(from) + (wide - thick) / 2, y(value)]
        const high = ground - top
        if (high < 0.5) return []
        const round = Math.min(ROUND, thick / 2, high)
        const outline = [
          `M${left.toFixed(1)} ${ground.toFixed(1)}V${(top + round).toFixed(1)}`,
          `q0 ${(-round).toFixed(1)} ${round.toFixed(1)} ${(-round).toFixed(1)}`,
          `h${(thick - 2 * round).toFixed(1)}`,
          `q${round.toFixed(1)} 0 ${round.toFixed(1)} ${round.toFixed(1)}V${ground.toFixed(1)}Z`,
        ].join('')
        return [svg('path', { d: outline, ...(from === pointed && { class: 'pointed' }) })]
      }),
    )
    element.classList.toggle('pointed', pointed !== undefined)

    const bar = shown.find(({ from }) => from === pointed)
    if (!bar) {
      tip.replaceChildren()
      return
    }
    tip.replaceChildren(
      html('b', {}, `${timeOfDay(bar.from)}–${timeOfDay(bar.from + HOUR)}`),
      html('span', {}, ' ', html('em', {}, `${formatNumber(bar.value)} ${unit}`)),
    )
    const middle = x(bar.from) + wide / 2
    const left = Math.min(Math.max(middle - tip.offsetWidth / 2, 0), width - tip.offsetWidth)
    tip.style.left = `${String(left)}px`
  }

  function point(at: number | undefined): void {
    if (at === pointed) return
    pointed = at
    draw()
  }

  element.addEventListener('pointermove', ({ clientX }) => {
    const { oldest, wide } = places()
    const column = Math.floor((clientX - element.getBoundingClientRect().left - LEFT) / wide)
    point(oldest + Math.min(Math.max(column, 0), HOURS - 1) * HOUR)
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
    const [first, last] = [shown[0]?.from, shown.at(-1)?.from]
    if (first === undefined || last === undefined) return
    const next = pointed === undefined ? last : pointed + (event.key === 'ArrowLeft' ? -HOUR : HOUR)
    point(Math.min(Math.max(next, first), last))
    spoken.textContent = tip.textContent
  })
  new ResizeObserver(draw).observe(element)

  return {
    element,
    draw: (bars) => {
      shown = bars
      draw()
    },
  }
}

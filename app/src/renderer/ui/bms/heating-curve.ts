import type { HeatingCurve } from '../../../shared/bms-api'
import { html, setText, svg } from '../dom'
import { formatNumber } from '../format'
import { roundNumbers } from '../trend'
import { createSlider } from './controls'
import { COLDEST, MILDEST, placeInWords, visibleLine, waterRange } from './curve'
import type { Context, Screen } from './screen'

const LEFT = 28
const RIGHT = 12
const TOP = 14
const BOTTOM = 20
/** Enough for the words beside the point. */
const WORDS = 130

/** How far a person can shift the curve, in °C. */
const FARTHEST = 10

/** The water temperature for each outdoor temperature, where the BMS is on it, and the shift. */
export function createHeatingCurve({ feed, send }: Context, first: HeatingCurve): Screen {
  const grid = svg('g', { class: 'grid' })
  const line = svg('path', { class: 'line' })
  const dot = svg('circle', { class: 'dot', r: '5' })
  const place = svg('text', { class: 'place' })
  const picture = svg('svg', { role: 'img' }, grid, line, dot, place)
  const chart = html('div', { class: 'heating-curve' }, picture)
  const old = html(
    'p',
    { class: 'muted' },
    'The weather station is silent, so its last value counts.',
  )
  const slider = createSlider(
    'Shift the curve',
    { min: -FARTHEST, max: FARTHEST, step: 1 },
    (value) => `${formatNumber(value)} °C`,
    (value) => send({ type: 'shift-heating-curve', shift_k: value }, 'The heating curve'),
  )

  let curve = first

  function draw(): void {
    const { clientWidth: width, clientHeight: height } = chart
    if (width <= LEFT + RIGHT || height <= TOP + BOTTOM) return
    const { from, to } = waterRange(curve)
    // The coldest weather is on the right, so that the line rises.
    const x = (outdoor: number) =>
      LEFT + ((MILDEST - outdoor) / (MILDEST - COLDEST)) * (width - LEFT - RIGHT)
    const y = (supply: number) => TOP + ((to - supply) / (to - from)) * (height - TOP - BOTTOM)
    picture.setAttribute('viewBox', `0 0 ${String(width)} ${String(height)}`)
    grid.replaceChildren(
      ...roundNumbers(from, to).flatMap((supply) => {
        const at = String(y(supply))
        const label = { x: String(LEFT - 5), y: String(y(supply) + 3.5), 'text-anchor': 'end' }
        return [
          svg('line', { x1: String(LEFT), x2: String(width - RIGHT), y1: at, y2: at }),
          svg('text', label, formatNumber(supply)),
        ]
      }),
      ...roundNumbers(COLDEST, MILDEST, 4).map((outdoor) =>
        svg(
          'text',
          { x: String(x(outdoor)), y: String(height - 5), 'text-anchor': 'middle' },
          formatNumber(outdoor),
        ),
      ),
    )
    const corners = visibleLine(curve).map(
      ({ outdoor_c: outdoor, supply_c: supply }) =>
        `${x(outdoor).toFixed(1)} ${y(supply).toFixed(1)}`,
    )
    line.setAttribute('d', `M${corners.join('L')}`)

    const words = placeInWords(curve)
    picture.setAttribute('aria-label', ['Heating curve', words].filter(Boolean).join(': '))
    setText(place, words)
    dot.style.display = curve.now ? '' : 'none'
    if (!curve.now) return
    const { outdoor_c: outdoor, supply_c: supply } = curve.now
    const at = x(Math.max(COLDEST, Math.min(MILDEST, outdoor)))
    dot.setAttribute('cx', String(at))
    dot.setAttribute('cy', String(y(supply)))
    // The line rises to the right, so there is room above it on the left, and below it on the right.
    const isAbove = at > LEFT + WORDS
    place.setAttribute('x', String(at + (isAbove ? -9 : 9)))
    place.setAttribute('y', String(y(supply) + (isAbove ? -8 : 15)))
    place.setAttribute('text-anchor', isAbove ? 'end' : 'start')
  }
  new ResizeObserver(draw).observe(chart)

  return {
    element: html('div', {}, html('h3', {}, 'Heating curve'), chart, old, slider.element),
    update: ({ control, points }) => {
      const next = control?.heating_curve
      if (!next) return
      const isNew = next !== curve
      curve = next
      if (isNew) draw()
      old.hidden = !next.now || points[next.outdoor_temperature]?.contact !== 'silent'
      slider.show(next.shift_k, feed.status === 'running')
    },
  }
}

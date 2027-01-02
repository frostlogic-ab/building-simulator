import type { RefrigerantPlace } from '../../shared/api'
import { typeOf } from '../equipment/type'
import { type Change, type Cycle, cyclesOf, sideWith, stateAfter } from '../flows/cycle'
import { REFRIGERANT, type RefrigerantState } from '../flows/refrigerant'
import {
  canPassCriticalPoint,
  type SaturationCurve,
  saturationOf,
  type Spot,
} from '../flows/saturation'
import type { Building } from '../state/building'
import { createAccuracyNote } from './details/accuracy'
import { howItWorks } from './details/how'
import { type Line, Rows, type Tab } from './details/rows'
import { words } from './details/words'
import { html, setText, svg } from './dom'
import { formatNumber, formatTemperature } from './format'
import { sensorLabels, type Size } from './labels'
import { roundNumbers } from './trend'
import './ph-diagram.css'

const LEFT = 30
const RIGHT = 8
const TOP = 12
const BOTTOM = 30

/** The air outside, in kPa. A gauge shows how much more the refrigerant has. */
const ATMOSPHERE = 101.325
/** Lines across the diagram, in bar on a gauge. */
const GAUGE_LINES = [0, 1, 2, 5, 10, 20, 50, 100]

/** What boils colder than this is seldom of interest, in °C. The diagram starts there. */
const COLDEST = -45
/** How far the diagram goes above the critical pressure, and to the right of the curve. */
const [ABOVE, BESIDE] = [1.8, 0.3]
/** The scale grows in steps of so many kJ/kg, so that it does not follow every small change. */
const STEP = 50

/** One round of the dot on the cycle, in seconds. */
const ROUND = 6

/** Where a cycle turns from one change to the next. */
export interface Corner {
  readonly number: number
  /** Such as `chiller-1/hot-gas`. */
  readonly id: string
  readonly name: string
  readonly place: RefrigerantPlace
  /** What starts here. */
  readonly change: Change
  /** As its sensor reports it, if it has one, and else as it was calculated. */
  readonly pressure: string
  readonly temperature: string
  /** Whether nothing goes round here now. */
  readonly isResting: boolean
}

/** The gas comes to a compressor, the hot gas leaves it, and so on. */
const CORNERS: Readonly<Record<Change, string>> = {
  compressing: 'Before the compressor',
  condensing: 'Behind the compressor',
  expanding: 'Before the valve',
  evaporating: 'Behind the valve',
}

/**
 * The same where the pressure drops twice, as in a plant with carbon dioxide: first before the receiver,
 * and then at each cabinet.
 */
const TWO_DROPS = {
  first: 'Before the first valve',
  between: 'Behind the first valve',
  last: 'Before the last valve',
} as const

/** `Carbon dioxide` is better known as CO₂. */
const shortName = ({ refrigerant, designation }: Cycle): string =>
  designation === 'R744' ? 'CO₂' : refrigerant

/** `chilled-gas` is Chilled. */
export const nameOf = ({ id }: Cycle): string =>
  words(id.slice(id.indexOf('/') + 1).replace(/-gas$/, ''))

/** What the label of a sensor in the 3D view says of a place. `undefined` where there is no sensor. */
function reportedAt(
  building: Building,
  at: string,
  quantity: 'refrigerant-pressure' | 'temperature',
): string | undefined {
  const [equipment = '', place] = at.split('/')
  const sensor = typeOf(building.model, equipment)?.sensors.find(
    ({ measures }) => typeof measures === 'object' && measures[quantity]?.place === place,
  )
  return sensor && sensorLabels(building, equipment).find(({ id }) => id === sensor.id)?.value
}

/** The same in the first of these places that has such a sensor. */
const reportedNear = (
  building: Building,
  places: readonly string[],
  quantity: Parameters<typeof reportedAt>[2],
): string | undefined =>
  places.map((at) => reportedAt(building, at, quantity)).find((it) => it !== undefined)

/** The corners of all cycles. One that two cycles share is there once. */
export function cornersOf(building: Building, cycles: readonly Cycle[]): Corner[] {
  const found = new Map<string, Corner>()
  const isShared = (from: string) =>
    cycles.filter(({ sides }) => sides.some((side) => side.from === from)).length > 1
  for (const cycle of cycles) {
    const drops = cycle.sides.filter((it) => it.change === 'expanding')
    cycle.sides.forEach((side, i) => {
      const { from, alike, change } = side
      const [place] = side.places
      if (!place) return
      const before = found.get(from)
      if (before) {
        if (cycle.isRunning) found.set(from, { ...before, isResting: false })
        return
      }
      const isBehindValve = change === 'condensing' && cycle.sides[i - 1]?.change === 'expanding'
      const name =
        drops.length < 2
          ? CORNERS[isBehindValve ? 'evaporating' : change]
          : isBehindValve
            ? TWO_DROPS.between
            : change === 'expanding'
              ? TWO_DROPS[side === drops[0] ? 'first' : 'last']
              : CORNERS[change]
      const whose = cycles.length > 1 && !isShared(from) ? `, ${nameOf(cycle).toLowerCase()}` : ''
      found.set(from, {
        number: found.size + 1,
        id: from,
        name: `${name}${whose}`,
        place,
        change,
        pressure:
          reportedNear(building, [from, ...alike], 'refrigerant-pressure') ??
          `${formatNumber((place.pressure - ATMOSPHERE) / 100, 2)} bar`,
        temperature:
          reportedNear(building, [from, ...alike], 'temperature') ??
          formatTemperature(place.temperature),
        isResting: !cycle.isRunning,
      })
    })
  }
  return [...found.values()]
}

type At = readonly [x: number, y: number]

/** What the diagram shows, in pixels from its upper left corner. */
export interface Picture {
  /** The lines of the grid, by what they say. */
  readonly pressures: readonly { readonly text: string; readonly y: number }[]
  readonly enthalpies: readonly { readonly text: string; readonly x: number }[]
  /** From cold liquid over the critical point to cold gas. It is empty without a table. */
  readonly curve: readonly At[]
  readonly zones: readonly { readonly text: string; readonly at: At }[]
  /** Where the curve ends, for a refrigerant that gets there on a hot day. */
  readonly critical: At | undefined
  /** The sides of the cycles that run. A circuit that rests has none. */
  readonly sides: readonly {
    readonly id: string
    readonly change: Change
    /** What the refrigerant is at its end. It gives the line its colour. */
    readonly state: RefrigerantState
    readonly part: string
    readonly parts: readonly string[]
    readonly line: readonly At[]
  }[]
  readonly corners: readonly {
    readonly corner: Corner
    readonly at: At
    /** Where its value is written, as seen from there. */
    readonly value: At
  }[]
}

interface Scale {
  readonly pressure: readonly [lowest: number, highest: number]
  readonly enthalpy: readonly [lowest: number, highest: number]
}

/**
 * The scale follows from the refrigerant, and not from the cycle, so that a cycle that grows is seen
 * to grow. Only something beside it makes it wider.
 */
function scaleOf(curve: SaturationCurve | undefined, spots: readonly Spot[]): Scale {
  const pressures = spots.map((it) => it.pressure)
  const enthalpies = spots.map((it) => it.enthalpy)
  const usual = curve
    ? {
        lowest: curve.liquid.find((it) => it.temperature >= COLDEST) ?? curve.critical,
        highest: Math.min(curve.highest, curve.critical.pressure * ABOVE),
        right: Math.max(...curve.gas.map((it) => it.enthalpy)),
      }
    : {
        lowest: { pressure: Math.min(...pressures) / 2, enthalpy: Math.min(...enthalpies) },
        highest: Math.max(...pressures) * 2,
        right: Math.max(...enthalpies),
      }
  const { lowest, highest, right } = usual
  const left = lowest.enthalpy - STEP / 2
  const wide = right + (right - left) * BESIDE
  const beyond = (value: number) => Math.ceil(Math.max(0, value) / STEP) * STEP
  const isBelow = pressures.some((it) => it < lowest.pressure)
  const isAbove = pressures.some((it) => it > highest)
  return {
    pressure: [
      isBelow ? (curve?.liquid[0]?.pressure ?? lowest.pressure) : lowest.pressure,
      isAbove ? (curve?.highest ?? highest) : highest,
    ],
    enthalpy: [
      left - beyond(left - Math.min(...enthalpies)),
      wide + beyond(Math.max(...enthalpies) - wide),
    ],
  }
}

export function pictureOf(
  cycles: readonly Cycle[],
  corners: readonly Corner[],
  curve: SaturationCurve | undefined,
  { width, height }: Size,
): Picture {
  const running = cycles.filter(({ isRunning }) => isRunning)
  const scale = scaleOf(curve, [
    ...corners.map(({ place }) => place),
    ...running.flatMap(({ sides }) => sides.flatMap(({ places }) => places)),
  ])
  const [lowest, highest] = scale.pressure
  const [left, right] = scale.enthalpy
  const x = (enthalpy: number) =>
    LEFT + ((enthalpy - left) / (right - left)) * (width - LEFT - RIGHT)
  const y = (pressure: number) =>
    TOP + (Math.log(highest / pressure) / Math.log(highest / lowest)) * (height - TOP - BOTTOM)
  const at = ({ enthalpy, pressure }: Spot): At => [x(enthalpy), y(pressure)]
  const isShown = ({ pressure }: Spot) => pressure >= lowest

  const nearest = (spots: readonly Spot[], pressure: number) =>
    spots.find((it) => it.pressure >= pressure)?.enthalpy ?? 0
  const zones = (): Picture['zones'] => {
    if (!curve) return []
    const [high, low] = [curve.critical.pressure * 0.55, lowest * 1.35]
    const [boils, liquid, gas] = [
      nearest(curve.liquid, high),
      nearest(curve.liquid, low),
      nearest(curve.gas, low),
    ]
    return [
      { text: 'liquid', at: [x(left + (boils - left) * 0.35), y(high)] },
      { text: 'mixture', at: [x((liquid + gas) / 2), y(low)] },
      { text: 'gas', at: [x((gas + right) / 2), y(low)] },
    ]
  }

  return {
    pressures: GAUGE_LINES.map((bar) => ({ bar, pressure: bar * 100 + ATMOSPHERE }))
      .filter(({ pressure }) => pressure >= lowest && pressure <= highest)
      .map(({ bar, pressure }) => ({ text: String(bar), y: y(pressure) })),
    enthalpies: roundNumbers(left, right, 6).map((it) => ({
      text: formatNumber(it),
      x: x(it),
    })),
    curve: curve
      ? [...curve.liquid.filter(isShown), ...curve.gas.filter(isShown).toReversed()].map(at)
      : [],
    zones: zones(),
    critical:
      curve && cycles.some((it) => canPassCriticalPoint(it.designation))
        ? at(curve.critical)
        : undefined,
    sides: running.flatMap((cycle) =>
      cycle.sides.map(({ change, part, parts, places, from }) => ({
        id: `${cycle.id} ${from}`,
        change,
        state: stateAfter({ change, places }),
        part,
        parts,
        line: places.map(at),
      })),
    ),
    corners: withValues(corners.map((corner) => ({ corner, at: at(corner.place) }))),
  }
}

/** Where the value of a corner is written: beside the cycle, where nothing else is. */
const BESIDE_CORNER: Readonly<Record<Change, { at: At; anchor: 'start' | 'middle' | 'end' }>> = {
  compressing: { at: [12, 4], anchor: 'start' },
  condensing: { at: [0, -12], anchor: 'middle' },
  expanding: { at: [0, -12], anchor: 'middle' },
  evaporating: { at: [-12, 4], anchor: 'end' },
}
/** The least distance between two values on top of each other, in pixels. */
const LINE_HEIGHT = 13

/** Moves the values apart where the corners of two cycles are close to each other. */
function withValues(corners: readonly { corner: Corner; at: At }[]): Picture['corners'] {
  const last = new Map<Change, number>()
  const moved = new Map<Corner, At>()
  for (const { corner, at } of corners.toSorted((a, b) => a.at[1] - b.at[1])) {
    const [x, y] = BESIDE_CORNER[corner.change].at
    const lowest = (last.get(corner.change) ?? -Infinity) + LINE_HEIGHT
    const down = corner.isResting ? 0 : Math.max(0, lowest - at[1])
    if (!corner.isResting) last.set(corner.change, at[1] + down)
    moved.set(corner, [x, y + down])
  }
  return corners.map((it) => ({ ...it, value: moved.get(it.corner) ?? it.at }))
}

const pathOf = (line: readonly At[]): string =>
  line.length > 0 ? `M${line.map(([x, y]) => `${x.toFixed(1)} ${y.toFixed(1)}`).join('L')}` : ''

/** Where on a line something is that has gone a share of its length. */
export function pointOn(line: readonly At[], share: number): At | undefined {
  const lengths = line.slice(1).map(([x, y], i) => {
    const [x0, y0] = line[i] ?? [x, y]
    return Math.hypot(x - x0, y - y0)
  })
  let left = share * lengths.reduce((sum, it) => sum + it, 0)
  for (const [i, length] of lengths.entries()) {
    const [from, to] = [line[i], line[i + 1]]
    if (from && to && left <= length) {
      const done = length > 0 ? left / length : 0
      return [from[0] + (to[0] - from[0]) * done, from[1] + (to[1] - from[1]) * done]
    }
    left -= length
  }
  return line.at(-1)
}

/** What each circuit does, in words. It is empty for one that runs alone. */
export function statesInWords(cycles: readonly Cycle[]): string[] {
  const [first] = cycles
  if (cycles.length === 1) {
    return first?.isRunning
      ? []
      : ['Resting. The compressor stands still, so nothing goes round the circuit.']
  }
  return cycles.map((it) =>
    it.isRunning
      ? `${nameOf(it)}: running`
      : `${nameOf(it)}: resting, because its compressor stands still`,
  )
}

/** The part that the user points at, here or in the 3D view. */
export interface Pointing {
  pointedPart: string | null
}

const HINT =
  'Point at a side of the cycle to see it in 3D. The pressures are above that of the air, as on a gauge.'

/**
 * The refrigerant of a piece of equipment by its pressure and its enthalpy, which is the heat in each
 * kilogram: where it boils, and the cycle that goes round now. It is hidden for equipment without a
 * compressor.
 */
export function createPhDiagram(equipment: string, pointing: Pointing): Tab {
  const title = html('h3')
  const states = html('ul', { class: 'cycle-states' })
  const grid = svg('g', { class: 'grid' })
  const dome = svg('path', { class: 'dome' })
  const saturation = svg('path', { class: 'saturation' })
  const zones = svg('g', { class: 'zones' })
  const sides = svg('g', { class: 'cycle' })
  const dots = svg('g', { 'aria-hidden': 'true' })
  const corners = svg('g', { class: 'corners', 'aria-hidden': 'true' })
  const drawing = svg('svg', { role: 'group' }, grid, dome, saturation, zones, sides, dots, corners)
  const chart = html('div', { class: 'chart ph' }, drawing)
  const caption = html('p', { class: 'caption muted' })
  const rows = html('tbody')
  const table = html(
    'table',
    { class: 'corner-values' },
    html(
      'thead',
      {},
      html(
        'tr',
        {},
        html('th', { scope: 'col' }, 'Corner'),
        html('th', { scope: 'col' }, 'Pressure'),
        html('th', { scope: 'col' }, 'Temperature'),
      ),
    ),
    rows,
  )
  const lines = new Rows(rows, createCornerRow)
  const section = html(
    'section',
    { class: 'ph-diagram' },
    title,
    states,
    chart,
    caption,
    table,
    createAccuracyNote(),
  )
  const motion = matchMedia('(prefers-reduced-motion: reduce)')

  let newest: Building | undefined
  let picture: Picture | undefined
  let sideElements: { element: SVGGElement; line: SVGPathElement; reach: SVGPathElement }[] = []
  let drawnSides = ''
  let cornerElements: { element: SVGGElement; value: SVGTextElement }[] = []
  let drawnCorners = ''
  let drawnAround = ''
  /** Whether it was here that the user pointed at a part. */
  let isPointing = false
  let frame: number | undefined
  let lastFrame = 0
  let gone = 0

  function point(part: string | null): void {
    isPointing = part !== null
    pointing.pointedPart = part
  }

  function draw(): void {
    const { clientWidth: width, clientHeight: height } = chart
    if (!newest || width <= LEFT + RIGHT || height <= TOP + BOTTOM) return
    const cycles = cyclesOf(newest, equipment)
    const [first] = cycles
    if (!first) return
    const found = cornersOf(newest, cycles)
    picture = pictureOf(cycles, found, saturationOf(first.designation), { width, height })
    drawing.setAttribute('viewBox', `0 0 ${String(width)} ${String(height)}`)
    drawAround(picture, { width, height })
    drawSides(picture)
    drawCorners(picture)
    lines.update(found, (row, corner) => {
      row.update(corner)
    })
  }

  /** The grid and the curve. They change only with the size and the refrigerant. */
  function drawAround(it: Picture, { width, height }: Size): void {
    const key = JSON.stringify([width, height, it.pressures, it.enthalpies, it.zones, it.critical])
    if (key === drawnAround) return
    drawnAround = key
    const text = (x: number, y: number, anchor: string, said: string) =>
      svg('text', { x: String(x), y: String(y), 'text-anchor': anchor }, said)
    grid.replaceChildren(
      ...it.pressures.flatMap(({ text: said, y }) => [
        svg('line', {
          x1: String(LEFT),
          x2: String(width - RIGHT),
          y1: String(y),
          y2: String(y),
        }),
        text(LEFT - 5, y + 3.5, 'end', said),
      ]),
      ...it.enthalpies.map(({ text: said, x }) => text(x, height - BOTTOM + 13, 'middle', said)),
      text(width - RIGHT, height - 2, 'end', 'Enthalpy, kJ/kg'),
      text(LEFT - 5, TOP - 3, 'end', 'bar'),
    )
    const path = pathOf(it.curve)
    dome.setAttribute('d', path && `${path}Z`)
    saturation.setAttribute('d', path)
    zones.replaceChildren(
      ...it.zones.map(({ at: [x, y], text: said }) => text(x, y, 'middle', said)),
    )
    if (!it.critical) return
    const [x, y] = it.critical
    // Above this line there is no liquid and no gas.
    zones.append(
      svg('line', { x1: String(LEFT), x2: String(width - RIGHT), y1: String(y), y2: String(y) }),
      svg('circle', { cx: String(x), cy: String(y), r: '3' }),
      text(LEFT + 3, y - 5, 'start', 'critical point'),
    )
  }

  function drawSides(it: Picture): void {
    const key = JSON.stringify(it.sides.map(({ id, part, state }) => [id, part, state]))
    if (key !== drawnSides) {
      drawnSides = key
      sideElements = it.sides.map(({ part, change, state }) => {
        const line = svg('path', { class: 'side' })
        line.style.stroke = REFRIGERANT[state].colour.getStyle()
        // Wider than what is seen, so that it is easy to hit.
        const reach = svg('path', { class: 'reach' })
        const [owner = '', name = ''] = part.split('/')
        const label = `${words(owner === equipment ? name : part.replace('/', ' '))}: ${change}`
        const element = svg(
          'g',
          {
            role: 'img',
            tabindex: '0',
            'aria-label': label,
            'data-part': part,
            'data-state': state,
          },
          line,
          reach,
        )
        for (const event of ['pointerenter', 'focus']) {
          element.addEventListener(event, () => {
            point(part)
          })
        }
        for (const event of ['pointerleave', 'blur']) {
          element.addEventListener(event, () => {
            point(null)
          })
        }
        return { element, line, reach }
      })
      sides.replaceChildren(...sideElements.map(({ element }) => element))
      // What was under the pointer has gone away without a word.
      if (isPointing) point(null)
    }
    const pointed = pointing.pointedPart
    let isAnyLit = false
    it.sides.forEach(({ line, parts }, i) => {
      const shown = sideElements[i]
      if (!shown) return
      const path = pathOf(line)
      shown.line.setAttribute('d', path)
      shown.reach.setAttribute('d', path)
      const isLit = pointed !== null && parts.includes(pointed)
      isAnyLit ||= isLit
      shown.element.classList.toggle('lit', isLit)
    })
    drawing.classList.toggle('pointed', isAnyLit)
  }

  function drawCorners(it: Picture): void {
    const key = JSON.stringify(it.corners.map(({ corner: { id, change } }) => [id, change]))
    if (key !== drawnCorners) {
      drawnCorners = key
      cornerElements = it.corners.map(({ corner: { number, change } }) => {
        const { anchor } = BESIDE_CORNER[change]
        const value = svg('text', { class: 'value', 'text-anchor': anchor })
        const element = svg(
          'g',
          {},
          svg('circle', { r: '7.5' }),
          svg('text', { y: '3.6', 'text-anchor': 'middle' }, String(number)),
          value,
        )
        return { element, value }
      })
      corners.replaceChildren(...cornerElements.map(({ element }) => element))
    }
    it.corners.forEach(({ corner: { temperature, isResting }, at: [x, y], value }, i) => {
      const shown = cornerElements[i]
      if (!shown) return
      shown.element.setAttribute('transform', `translate(${x.toFixed(1)} ${y.toFixed(1)})`)
      shown.element.classList.toggle('resting', isResting)
      shown.value.setAttribute('x', value[0].toFixed(1))
      shown.value.setAttribute('y', value[1].toFixed(1))
      setText(shown.value, temperature)
    })
  }

  /** Lets a dot go round each cycle that runs, for as long as the diagram is on the page. */
  function move(now: number): void {
    frame = undefined
    if (!section.isConnected) {
      dots.replaceChildren()
      // It was taken away from under the pointer.
      if (isPointing) point(null)
      return
    }
    const mode = newest?.mode.type
    const stands = motion.matches || mode === 'paused' || mode === 'step'
    if (!stands) gone += (now - lastFrame) / 1000 / ROUND
    lastFrame = now
    const rounds = motion.matches ? [] : roundsOf(picture)
    while (dots.childElementCount > rounds.length) dots.lastElementChild?.remove()
    while (dots.childElementCount < rounds.length) dots.append(svg('circle', { r: '4' }))
    rounds.forEach((line, i) => {
      const [x, y] = pointOn(line, gone % 1) ?? [0, 0]
      dots.children[i]?.setAttribute('cx', x.toFixed(1))
      dots.children[i]?.setAttribute('cy', y.toFixed(1))
    })
    frame = requestAnimationFrame(move)
  }

  new ResizeObserver(draw).observe(chart)

  return {
    elements: [section],
    update: (building) => {
      newest = building
      const cycles = cyclesOf(building, equipment)
      section.hidden = cycles.length === 0
      const [first] = cycles
      if (!first) return
      setText(title, `${shortName(first)} in the circuit`)
      drawing.setAttribute(
        'aria-label',
        `${shortName(first)}: pressure and enthalpy around the circuit`,
      )
      const said = statesInWords(cycles)
      states.hidden = said.length === 0
      if (said.join() !== [...states.children].map((it) => it.textContent).join()) {
        states.replaceChildren(...said.map((it) => html('li', {}, it)))
      }
      // Two cycles need more room between their low pressures.
      chart.classList.toggle('tall', cycles.length > 1)
      setText(caption, captionOf(building, equipment, cycles, pointing.pointedPart))
      draw()
      if (frame === undefined) {
        lastFrame = performance.now()
        frame = requestAnimationFrame(move)
      }
    },
  }
}

/** The whole line of each cycle, from its compressor round to it again. */
function roundsOf(picture: Picture | undefined): At[][] {
  const rounds = new Map<string, At[]>()
  for (const { id, line } of picture?.sides ?? []) {
    const cycle = id.slice(0, id.indexOf(' '))
    rounds.set(cycle, [...(rounds.get(cycle) ?? []), ...line])
  }
  return [...rounds.values()]
}

/** What the part does that the user points at. */
function captionOf(
  building: Building,
  equipment: string,
  cycles: readonly Cycle[],
  pointed: string | null,
): string {
  if (pointed === null || !cycles.some((it) => sideWith(it, pointed))) return HINT
  const [owner = '', part] = pointed.split('/')
  const step = howItWorks(building, owner).find(({ id }) => id === part)
  if (!step) return HINT
  const name =
    owner === equipment
      ? step.title
      : (building.model.equipment.find(({ id }) => id === owner)?.name ?? step.title)
  return `${name}: ${step.text}`
}

function createCornerRow(id: string): Line & { update: (corner: Corner) => void } {
  const [number, name] = [html('i'), html('span')]
  const [pressure, temperature] = [html('td'), html('td')]
  const element = html(
    'tr',
    { 'data-corner': id },
    html('th', { scope: 'row' }, number, ' ', name),
    pressure,
    temperature,
  )
  return {
    element,
    update: (corner) => {
      element.classList.toggle('resting', corner.isResting)
      setText(number, String(corner.number))
      setText(name, corner.name)
      setText(pressure, corner.pressure)
      setText(temperature, corner.temperature)
    },
  }
}

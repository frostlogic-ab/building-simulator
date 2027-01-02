import type { Building } from '../../state/building'
import { type Chart, createChart, lookOfLine } from '../chart'
import { html, setText } from '../dom'
import { formatNumber } from '../format'
import { createHoursChart, type HoursChart } from '../hours-chart'
import type { Selection } from '../view'
import type { Changes } from '../changes'
import { createAccuracyNote } from './accuracy'
import { buildingInWords, lastChanges, roomInWords } from './building'
import { createControls } from './control-panel'
import {
  breakerSwitches,
  buildingSwitches,
  conditions,
  equipmentControls,
  roomControls,
  weatherCredit,
} from './controls'
import { equipmentInWords, type Fact, type Row } from './equipment'
import { hasRefrigerant, typeOf } from '../../equipment/type'
import { howItWorks, type Step } from './how'
import { type Line, Rows, type Tab } from './rows'
import { useByHour, waterCounterOf } from './water-use'
import { roomTrend, type Trend, trendOf, type Trends } from './trends'

export interface Heading {
  /** Empty for what has none. */
  readonly code: string
  readonly title: string
  readonly place: string
  /** What the page is about, for those who listen. */
  readonly name: string
}

/** What the panel shows about one thing. */
export interface Page {
  readonly elements: readonly HTMLElement[]
  /** The part that scrolls. */
  readonly body: HTMLElement
  /** Shows the program that runs it, if the page can. */
  showProgram?(): void
  /** Shows the newest values. Gives nothing when the thing is not in the building any more. */
  update(building: Building): Heading | undefined
}

type Select = (selection: Selection) => void

/** How many changes the activity list shows at first, and when the user wants to see more. */
const CHANGES = 7
const ALL_CHANGES = 200

/** The part of a page that scrolls. The keyboard can scroll it too. */
const createBody = (role: 'region' | 'tabpanel') =>
  html('div', { class: 'body', role, tabindex: '0' })

/**
 * `missed` has what the BMS looks for in vain, `cabinets` all that keep goods cold, `access` lets other computers connect, and `tour` starts
 * the tour of the building.
 */
export function createBuildingPage(
  changer: Changes,
  missed: Tab,
  cabinets: Tab,
  access: Tab,
  tour: HTMLElement,
): Page {
  const rooms = html('dd')
  const outdoors = html('dd')
  const changes = html('ol')
  const none = html('p', { class: 'muted' }, 'Changes that you or the BMS make are listed here.')
  const more = html('button', { type: 'button', class: 'more', 'aria-expanded': 'false' })
  const switches = createControls(changer, 'Switch things off')
  const weather = createControls(changer, 'Conditions')
  const credit = html('p', { class: 'credit' })
  weather.element.append(credit)
  const body = createBody('region')
  body.append(
    tour,
    html(
      'dl',
      { class: 'big' },
      html('div', {}, html('dt', {}, 'Rooms'), rooms),
      html('div', {}, html('dt', {}, 'Outdoors'), outdoors),
    ),
    ...missed.elements,
    ...cabinets.elements,
    switches.element,
    weather.element,
    ...access.elements,
    html('section', { class: 'activity' }, html('h3', {}, 'Activity'), changes, none, more),
  )
  let shown: Building['activity'] | undefined
  let newest: Building | undefined
  let isLong = false

  function showChanges(building: Building): void {
    const all = lastChanges(building, ALL_CHANGES)
    const last = isLong ? all : all.slice(0, CHANGES)
    none.hidden = last.length > 0
    more.hidden = all.length <= CHANGES
    setText(more, isLong ? 'Show fewer changes' : 'Show more changes')
    changes.replaceChildren(
      ...last.map(({ time, what, change, who }) =>
        html(
          'li',
          {},
          html('span', { class: 'muted' }, time),
          html('div', {}, html('b', {}, what), html('small', {}, change)),
          html('span', { class: 'who' }, who),
        ),
      ),
    )
  }
  more.addEventListener('click', () => {
    isLong = !isLong
    more.setAttribute('aria-expanded', String(isLong))
    if (newest) showChanges(newest)
  })

  return {
    elements: [body],
    body,
    update: (building) => {
      const words = buildingInWords(building)
      setText(rooms, words.rooms)
      setText(outdoors, words.outdoors)
      missed.update(building)
      cabinets.update(building)
      access.update(building)
      switches.update(building, buildingSwitches(building))
      weather.update(building, conditions(building))
      setText(credit, weatherCredit(building))
      newest = building
      if (building.activity !== shown) {
        shown = building.activity
        showChanges(building)
      }
      return { code: '', title: 'Building', place: words.description, name: 'the building' }
    },
  }
}

export function createRoomPage(id: string, trends: Trends, select: Select, changer: Changes): Page {
  const temperature = html('dd')
  const big = html('div', {}, html('dt', {}, 'Temperature'), temperature)
  const chart = createTrendBox(trends)
  const values = createValues()
  const controls = createControls(changer)
  const list = html('div', { class: 'list' })
  const inRoom = html('section', {}, html('h3', {}, 'In this room'), list)
  const rows = new Rows(list, (key) =>
    createLink(() => {
      select({ kind: 'equipment', id: key })
    }),
  )
  const body = createBody('region')
  body.append(
    html('dl', { class: 'big' }, big),
    chart.element,
    values.element,
    controls.element,
    inRoom,
  )

  return {
    elements: [body],
    body,
    update: (building) => {
      const words = roomInWords(building, id)
      if (!words) return undefined
      setText(temperature, words.temperature)
      chart.update(building, roomTrend(building, id), words.name)
      const changeable = roomControls(building, id)
      // What can be changed has its value next to the control.
      const facts = words.values.filter(({ name }) => !changeable.some((it) => it.name === name))
      values.update(facts.map((it) => ({ ...it, id: it.name })))
      controls.update(building, changeable)
      inRoom.hidden = words.equipment.length === 0
      rows.update(words.equipment, (link, it) => {
        link.update(it.name, it.code, it.value)
      })
      return { code: '', title: words.name, place: words.area, name: words.name }
    },
  }
}

/**
 * `program` is the tab for a program of your own that runs it, and `network` the one that says how to
 * reach it over the network. `place` moves and removes it, `diagram` shows its refrigerant, and `tour`
 * how it works.
 */
export function createEquipmentPage(
  id: string,
  trends: Trends,
  select: Select,
  changer: Changes,
  program: Tab,
  network: Tab,
  place: Tab,
  diagram: Tab,
  tour: Tab,
): Page {
  const light = html('i', { 'aria-hidden': 'true' })
  const statusText = html('span')
  const status = html('p', { class: 'status' }, light, statusText)

  const body = createBody('tabpanel')
  body.id = 'details-body'
  const live = createLiveTab(id, trends, select, changer, place, diagram)
  const how = createHowTab(id, tour)
  const tabs = [
    { name: 'Live', content: live },
    { name: 'How it works', content: how },
    { name: 'Program', content: program },
    { name: 'Network', content: network },
  ].map(({ name, content }) => ({
    content,
    button: html('button', { type: 'button', role: 'tab', 'aria-controls': body.id }, name),
  }))
  let chosen = tabs[0]
  let newest: Building | undefined

  function choose(tab: (typeof tabs)[number]): void {
    chosen = tab
    for (const it of tabs) {
      it.button.setAttribute('aria-selected', String(it === tab))
      it.button.tabIndex = it === tab ? 0 : -1
    }
    body.replaceChildren(...tab.content.elements)
    body.scrollTop = 0
    if (newest) tab.content.update(newest)
  }
  const bar = html(
    'div',
    { class: 'tabs', role: 'tablist', 'aria-label': 'Details' },
    ...tabs.map(({ button }) => button),
  )
  tabs.forEach((tab) => {
    tab.button.addEventListener('click', () => {
      choose(tab)
    })
    tab.button.addEventListener('keydown', ({ key }) => {
      const step = { ArrowLeft: -1, ArrowRight: 1 }[key]
      if (!step) return
      const there = tabs.filter((it) => !it.button.hidden)
      const next = there[(there.indexOf(tab) + step + there.length) % there.length]
      if (!next) return
      choose(next)
      next.button.focus()
    })
  })
  if (chosen) choose(chosen)

  return {
    elements: [status, bar, body],
    body,
    showProgram: () => {
      const tab = tabs.find(({ content }) => content === program)
      if (tab && !tab.button.hidden) choose(tab)
    },
    update: (building) => {
      newest = building
      const words = equipmentInWords(building, id)
      if (!words) return undefined
      light.className = words.status.light
      setText(statusText, words.status.text)
      for (const { button, content } of tabs) button.hidden = content.isOf?.(building) === false
      if (chosen?.button.hidden && tabs[0]) choose(tabs[0])
      chosen?.content.update(building)
      return { code: words.code, title: words.name, place: words.place, name: words.name }
    },
  }
}

function createLiveTab(
  id: string,
  trends: Trends,
  select: Select,
  changer: Changes,
  actions: Tab,
  diagram: Tab,
): Tab {
  const chart = createTrendBox(trends)
  const use = createUseBox(trends)
  const [main, table] = [createTable(), createTable()]
  const controls = createControls(changer)
  const keys = createValues()
  const [about, facts] = [createValues(), createValues()]
  const breakers = createControls(changer, 'Breakers')
  const nothing = html('p', { class: 'muted' }, 'It measures nothing, and has no controls.')
  let room: string | undefined
  const link = createLink(() => {
    if (room !== undefined) select({ kind: 'room', id: room })
  })
  const place = html('div', { class: 'list' }, link.element)

  return {
    elements: [
      ...diagram.elements,
      keys.element,
      chart.element,
      use.element,
      main.element,
      about.element,
      controls.element,
      ...actions.elements,
      table.element,
      facts.element,
      breakers.element,
      nothing,
      place,
    ],
    update: (building) => {
      actions.update(building)
      diagram.update(building)
      const trend = trendOf(building, id)
      const ofGoods = trend?.lines.find(({ name }) => name === 'Goods')
      const goods = ofGoods && trends.samplesOf(ofGoods)
      // The goods matter most, also where the cabinet has a circuit of its own.
      const [cycle] = diagram.elements
      if (ofGoods && cycle?.previousElementSibling !== chart.element) cycle?.before(chart.element)
      const words = equipmentInWords(building, id, goods)
      if (!words) return
      keys.update(words.keys)
      chart.update(building, trend, words.name)
      use.update(building, id, words.name)
      // How a cabinet keeps its goods cold comes before what can be changed on it.
      const first = words.main ?? { rows: 0, facts: 0 }
      main.update(words.rows.slice(0, first.rows))
      table.update(words.rows.slice(first.rows))
      const changeable = equipmentControls(building, id)
      controls.update(building, changeable)
      const switches = breakerSwitches(building, id)
      breakers.update(building, switches)
      // A switch says itself what it is at.
      const shown = new Set<string>(
        [...changeable, ...switches].flatMap(({ points = [] }) => points),
      )
      about.update(words.facts.slice(0, first.facts))
      facts.update(words.facts.slice(first.facts).filter((it) => !shown.has(it.id)))
      nothing.hidden = words.rows.length + words.facts.length + changeable.length > 0
      room = building.model.equipment.find((it) => it.id === id)?.room
      const inRoom = room === undefined ? undefined : roomInWords(building, room)
      place.hidden = !inRoom
      if (inRoom) link.update(inRoom.name, 'Show the room', inRoom.temperature)
    },
  }
}

function createHowTab(id: string, tour: Tab): Tab {
  const list = html('ol', { class: 'how' })
  const nothing = html('p', { class: 'muted' }, 'There is nothing to tell about it yet.')
  const rough = createAccuracyNote()
  const steps = new Rows(list, createStep)
  // A tour tells the same in fewer words, so the list of all parts waits below it.
  const summary = html('summary', {}, 'All parts, with their values')
  const parts = html('details', { class: 'all-parts' }, summary, list)
  let hadTour: boolean | undefined
  return {
    elements: [...tour.elements, rough, parts, nothing],
    update: (building) => {
      const shown = howItWorks(building, id)
      tour.update(building)
      const hasTour = tour.isOf?.(building) === true
      if (hasTour !== hadTour) parts.open = !hasTour
      hadTour = hasTour
      summary.hidden = !hasTour
      rough.hidden = !hasRefrigerant(typeOf(building.model, id))
      nothing.hidden = shown.length > 0
      steps.update(shown, (step, it) => {
        step.update(it)
      })
    },
  }
}

function createRow(): Line & { update: (row: Row) => void } {
  const name = html('span')
  const decider = html('small')
  const cells = [html('td'), html('td'), html('td')] as const
  const element = html('tr', {}, html('th', { scope: 'row' }, name, decider), ...cells)
  return {
    element,
    update: (row) => {
      setText(name, row.name)
      setText(decider, row.decider)
      setText(cells[0], row.commanded)
      setText(cells[1], row.true)
      setText(cells[2], row.measured)
    },
  }
}

/** Names with one value each. */
/** What was asked for, what is true and what is measured. It is not there without rows. */
function createTable(): { element: HTMLElement; update: (rows: readonly Row[]) => void } {
  const lines = html('tbody')
  const heads = ['Commanded', 'True', 'Measured'].map((name) => html('th', { scope: 'col' }, name))
  const corner = html('td', {}, html('span', { class: 'visually-hidden' }, 'Value'))
  const element = html('table', {}, html('thead', {}, html('tr', {}, corner, ...heads)), lines)
  const rows = new Rows(lines, createRow)
  return {
    element,
    update: (all) => {
      element.hidden = all.length === 0
      rows.update(all, (row, it) => {
        row.update(it)
      })
    },
  }
}

function createValues(): { element: HTMLElement; update: (facts: readonly Fact[]) => void } {
  const element = html('dl', { class: 'values' })
  const rows = new Rows(element, () => {
    const [name, value] = [html('dt'), html('dd')]
    return { element: html('div', {}, name, value), name, value }
  })
  return {
    element,
    update: (facts) => {
      element.hidden = facts.length === 0
      rows.update(facts, (row, fact) => {
        setText(row.name, fact.name)
        setText(row.value, fact.value)
      })
    },
  }
}

/** A button that goes to a room or a piece of equipment. */
function createLink(go: () => void) {
  const [name, note, value] = [html('span'), html('small'), html('b')]
  const element = html('button', { type: 'button' }, name, ' ', note, ' ', value)
  element.addEventListener('click', go)
  return {
    element,
    update: (...texts: [name: string, note: string, value: string]) => {
      setText(name, texts[0])
      setText(note, texts[1])
      setText(value, texts[2])
    },
  }
}

function createStep(): Line & { update: (step: Step) => void } {
  const [title, text] = [html('h3'), html('p')]
  const live = createValues()
  return {
    element: html('li', {}, title, text, live.element),
    update: (step) => {
      setText(title, step.title)
      setText(text, step.text)
      // Three versions of one value have the same point.
      live.update(step.live.map((it) => ({ ...it, id: `${it.id} ${it.name}` })))
    },
  }
}

/** When the run began, in seconds after midnight. */
function startOfDayOf({ model }: Building): number {
  const [hour = 0, minute = 0] = model.start.slice(11, 16).split(':').map(Number)
  return hour * 3600 + minute * 60
}

/** How much water was used in each hour of the last day, for what has a water meter. */
function createUseBox(trends: Trends) {
  const total = html('p', { class: 'total' })
  const element = html(
    'section',
    { class: 'trend-box', hidden: '' },
    html('div', {}, html('h3', {}, 'Water used, last 24 hours'), total),
  )
  let chart: HoursChart | undefined
  let drawnAt: number | undefined
  return {
    element,
    update: (building: Building, equipment: string, name: string) => {
      const counter = waterCounterOf(building, equipment)
      element.hidden = !counter
      if (!counter || drawnAt === building.seconds) return
      drawnAt = building.seconds
      if (!chart) {
        chart = createHoursChart(`${name}: water used in each hour, last 24 hours`, 'l')
        element.append(chart.element)
      }
      const hours = useByHour(trends.samplesOf(counter), startOfDayOf(building))
      const litres = hours.reduce((sum, hour) => sum + hour.litres, 0)
      setText(total, `${formatNumber(litres)} l`)
      chart.draw(hours.map((hour) => ({ from: hour.from, value: hour.litres })))
    },
  }
}

/** The chart with its title, and what each line is. */
function createTrendBox(trends: Trends) {
  const title = html('h3')
  const keys = html('p', { class: 'keys muted', 'aria-hidden': 'true' })
  const element = html('section', { class: 'trend-box' }, html('div', {}, title, keys))
  let chart: Chart | undefined
  let shown = ''
  let startOfDay = 0
  /** The simulated time that the chart shows. */
  let drawnAt: number | undefined

  return {
    element,
    update: (building: Building, trend: Trend | undefined, name: string) => {
      element.hidden = !trend
      startOfDay = startOfDayOf(building)
      const key = JSON.stringify(trend)
      if (key === shown) {
        if (building.seconds !== drawnAt) chart?.draw()
        drawnAt = building.seconds
        return
      }
      shown = key
      drawnAt = building.seconds
      chart?.element.remove()
      chart = undefined
      if (!trend) return
      setText(title, `${trend.title}, last 24 hours`)
      const series = trend.lines.map((line) => ({
        name: line.name,
        samples: () => trends.samplesOf(line),
        dashed: line.name === 'Commanded',
        isCold: line.name === 'Air',
      }))
      keys.replaceChildren(
        ...series.map((it) =>
          html('span', {}, html('i', { class: `key ${lookOfLine(it)}` }), it.name),
        ),
      )
      chart = createChart(series, {
        label: `${name}: ${trend.title.toLowerCase()}, last 24 hours`,
        unit: trend.unit,
        decimals: trend.decimals,
        startOfDay: () => startOfDay,
      })
      element.append(chart.element)
      chart.draw()
    },
  }
}

import type { AddressList } from '../../../shared/bms-api'
import { html, icon, setText } from '../dom'
import { createAlarms } from './alarms'
import { createDevices } from './devices'
import type { BmsFeed, Known, Status } from './feed'
import { createOverview } from './overview'
import { createSchedule } from './schedule'
import type { Context, Screen } from './screen'
import { createTraffic } from './traffic'
import { createTrends } from './trends'
import { formatMoment } from './words'
import './bms.css'

const CROSS = 'm4 4 8 8M12 4l-8 8'

const TABS: readonly { name: string; create: (context: Context, first: Known) => Screen }[] = [
  { name: 'Overview', create: createOverview },
  { name: 'Devices', create: createDevices },
  { name: 'Schedule', create: createSchedule },
  { name: 'Alarms', create: createAlarms },
  { name: 'Trends', create: createTrends },
  { name: 'Traffic', create: createTraffic },
]
const ALARMS = 'Alarms'

const RUNNING: Record<Status, string> = {
  starting: 'Starting',
  running: 'Running',
  stopped: 'Stopped',
  failed: 'Stopped',
  absent: 'Not there',
}

/** How long a BMS may take to give its stored values before it is stopped, in milliseconds. */
const TIME_TO_LOAD = 1000

const EXPLANATIONS: Record<Status, string> = {
  starting: 'The BMS starts.',
  running: 'Shows only what the network tells it',
  stopped: 'Stopped. Equipment carries on with its last settings.',
  failed: 'The BMS could not start.',
  absent: 'This building has no BMS.',
}

const sleep = (time: number) => new Promise((resolve) => setTimeout(resolve, time))

/** A BMS that starts again tells the same. The user then keeps the screen as it is. */
const isSame = (a: Known['project'] | undefined, b: Known['project']): boolean =>
  a === b || JSON.stringify(a) === JSON.stringify(b)

export interface BmsActions {
  /** Starts or stops the BMS. Settles when that is done. */
  readonly run: (on: boolean) => Promise<void>
  readonly close: () => void
  /** Adds devices to the project of the BMS, and tells the user what came of it. */
  readonly addDevices: (devices: readonly AddressList[]) => Promise<void>
  /** Tells the user something in a sentence. */
  readonly say: (text: string) => void
}

/**
 * The screens of the BMS. They show what the BMS knows, which can differ from what the building is
 * really like. Nothing in this folder may therefore read the state of the core.
 */
export function createBms(
  feed: BmsFeed,
  { run, close, addDevices, say }: BmsActions,
): { elements: HTMLElement[]; setVisible: (isVisible: boolean) => void } {
  const context: Context = {
    feed,
    addDevices,
    send: async (command, what) => {
      const outcome = await feed.send(command)
      if (!outcome.accepted) say(`${what} was not changed: ${outcome.reason}.`)
    },
  }

  const explanation = html('p', { class: 'muted' })
  const running = html('span', { 'aria-hidden': 'true' })
  const power = html('input', { type: 'checkbox', role: 'switch', 'aria-label': 'BMS running' })
  let isChanging = false
  power.addEventListener('change', () => {
    isChanging = true
    power.disabled = true
    const change = async (on: boolean) => {
      // The trends are then still there when it has stopped.
      if (!on) await Promise.race([feed.loadAllTrends(), sleep(TIME_TO_LOAD)])
      await run(on)
    }
    void change(power.checked).finally(() => {
      isChanging = false
      show()
    })
  })
  const cross = html('button', { type: 'button', 'aria-label': 'Close the BMS' }, icon(CROSS))
  cross.addEventListener('click', close)

  const panel = html('div', { id: 'bms-panel', role: 'tabpanel' })
  const lastKnown = html('p', { class: 'last-known' })
  const nothing = html('p', { class: 'muted' }, 'The BMS has not read anything yet.')
  const place = html('div')
  panel.append(lastKnown, nothing, place)

  const count = html('em', { class: 'count' })
  const tabs = TABS.map(({ name }, index) => {
    const tab = html('button', { type: 'button', role: 'tab', 'aria-controls': panel.id }, name)
    if (name === ALARMS) tab.append(' ', count)
    tab.addEventListener('click', () => {
      choose(index)
    })
    return tab
  })
  const list = html('div', { class: 'tabs', role: 'tablist', 'aria-label': 'BMS screens' }, ...tabs)
  list.addEventListener('keydown', ({ key }) => {
    const step = key === 'ArrowRight' ? 1 : key === 'ArrowLeft' ? -1 : 0
    if (step === 0) return
    choose((chosen + step + tabs.length) % tabs.length)
    tabs[chosen]?.focus()
  })

  let isVisible = false
  let chosen = 0
  let screen: Screen | undefined
  /** The project that `screen` was made for. */
  let project: Known['project'] | undefined

  function choose(index: number): void {
    chosen = index
    screen = undefined
    panel.scrollTop = 0
    show()
  }

  function show(): void {
    if (!isVisible) return
    const { status, known, openAlarms } = feed
    setText(explanation, EXPLANATIONS[status])
    setText(running, RUNNING[status])
    if (!isChanging) {
      power.checked = status === 'running' || status === 'starting'
      power.disabled = status === 'starting' || status === 'absent'
    }
    setText(count, openAlarms > 0 ? String(openAlarms) : '')
    tabs.forEach((tab, index) => {
      tab.ariaSelected = String(index === chosen)
      tab.tabIndex = index === chosen ? 0 : -1
    })
    panel.ariaLabel = TABS[chosen]?.name ?? ''

    const isOld = known !== undefined && status !== 'running'
    panel.classList.toggle('old', isOld)
    lastKnown.hidden = !isOld || known.time === null
    if (known?.time != null) {
      const { time_zone: zone } = known.project
      setText(lastKnown, `Last known values, from ${formatMoment(known.time, zone)}`)
    }
    nothing.hidden = known !== undefined || status === 'absent'
    if (!known) return

    if (!screen || !isSame(project, known.project)) {
      project = known.project
      screen = TABS[chosen]?.create(context, known)
      if (screen) place.replaceChildren(screen.element)
    }
    screen?.update(known)
  }
  feed.subscribe(show)

  const header = html(
    'div',
    { class: 'bms-header' },
    html('div', {}, html('h2', {}, 'Building management'), explanation),
    html('label', { class: 'switch' }, running, power, html('i')),
    cross,
  )
  return {
    elements: [header, list, panel],
    setVisible: (visible) => {
      isVisible = visible
      show()
    },
  }
}

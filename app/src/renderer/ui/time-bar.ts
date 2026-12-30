import { History } from '../state/history'
import type { Replay } from '../state/replay'
import type { Store } from '../state/store'
import { html, icon, setPressed, setText } from './dom'
import { formatTemperature } from './format'
import { roomTemperature } from './systems'
import { SPEEDS, TimeControl, timeInWords } from './time'
import { createTrend } from './trend'
import type { View } from './view'

const PAUSE = 'M5.5 3.5v9M10.5 3.5v9'

/**
 * What has a use for the space bar itself. A slider has none. It keeps the focus after a click, and the
 * space bar must still pause then.
 */
const USES_SPACE = [
  'button',
  'input:not([type="range"])',
  'select',
  'textarea',
  'a[href]',
  'summary',
  '[contenteditable]',
  '[role="dialog"]',
  'dialog',
].join()

/**
 * The simulated time, how fast it goes, and what the rooms did in the last 24 hours of it. `record`
 * is what records the run. While a recording is shown, the bar steers `replay`, and `timeline` is
 * there instead of the rooms.
 */
export function createTimeBar(
  store: Store,
  view: View,
  replay: Replay,
  record: HTMLElement,
  timeline: HTMLElement,
  refused: (reason: string) => void,
): HTMLElement {
  const ofBuilding = new TimeControl((command) => store.commands.send(command), refused)
  // Each of them remembers its own speed over a pause.
  const ofReplay = new TimeControl((command) => {
    if (command.type === 'set-mode') replay.setMode(command.mode)
    return Promise.resolve({ accepted: true })
  }, refused)
  let control = ofBuilding

  const minutes = html('span')
  const seconds = html('small')
  const clock = html('time', {}, minutes, seconds)
  const date = html('span', { class: 'date' })

  const pause = html('button', { type: 'button', 'aria-label': 'Pause' }, icon(PAUSE))
  pause.title = 'Pause (Space)'
  pause.addEventListener('click', () => {
    control.togglePause()
  })
  const speeds = SPEEDS.map((speed) => {
    const button = html('button', { type: 'button' }, `${String(speed)}×`)
    button.addEventListener('click', () => {
      control.setSpeed(speed)
    })
    return { speed, button }
  })

  const trueSpeed = html('b')
  const measured = html('p', { class: 'true-speed' }, 'True speed ', trueSpeed)
  const pace = html('p')
  const others = html('p', {}, 'Outside software is not waited for')

  const history = new History()
  let startOfDay = 0
  const trend = createTrend(history, 'Room temperature, last 24 hours', () => startOfDay)
  const temperature = html('span')

  const rooms = html(
    'div',
    { class: 'rooms' },
    html('h2', {}, 'Rooms, last 24 h ', temperature),
    trend.element,
  )

  addEventListener('keydown', (event) => {
    if (event.key !== ' ' || event.repeat || event.ctrlKey || event.altKey || event.metaKey) return
    if (event.target instanceof Element && event.target.closest(USES_SPACE)) return
    event.preventDefault()
    control.togglePause()
  })

  store.subscribe(() => {
    const { building, status } = store
    const isReplay = status === 'replay'
    control = isReplay ? ofReplay : ofBuilding
    for (const button of [pause, ...speeds.map((it) => it.button)]) {
      button.disabled = status !== 'running' && !isReplay
    }
    if (!building) return

    // The film view and a tour set their own speeds, and then put back the one from before.
    if (!view.isBorrowed) control.follow(building.mode)
    const now = timeInWords(building)
    clock.dateTime = building.time
    setText(minutes, now.clock)
    setText(seconds, now.seconds)
    setText(date, now.date)
    setPressed(pause, now.paused)
    for (const { speed, button } of speeds) setPressed(button, speed === now.chosen)
    setText(trueSpeed, now.trueSpeed)
    measured.classList.toggle('slower', now.slower)
    setText(pace, now.pace)
    // Nothing is worked out in a recording, so it has no speed of its own.
    measured.hidden = isReplay
    others.hidden = isReplay || !now.tooFastForOthers
    rooms.hidden = isReplay
    // The history is that of the building that runs. What happens in a shot is put back, and would
    // push the oldest hours out of it.
    if (isReplay || view.isBorrowed) return

    const average = roomTemperature(building)
    if (average === undefined) return
    setText(temperature, formatTemperature(average))
    const [hour, minute] = building.model.start.slice(11, 16).split(':').map(Number)
    startOfDay = (hour ?? 0) * 3600 + (minute ?? 0) * 60
    if (history.add(building.seconds, average)) trend.draw()
  })

  return html(
    'footer',
    { id: 'bottom' },
    html('div', { class: 'clock' }, clock, date),
    html(
      'div',
      { class: 'choice speeds', role: 'group', 'aria-label': 'Speed of time' },
      pause,
      ...speeds.map(({ button }) => button),
    ),
    record,
    html('div', { class: 'pace' }, measured, pace, others),
    rooms,
    timeline,
  )
}

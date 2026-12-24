import { History } from '../state/history'
import type { Store } from '../state/store'
import { html, icon, setPressed, setText } from './dom'
import { formatTemperature } from './format'
import { roomTemperature } from './systems'
import { SPEEDS, TimeControl, timeInWords } from './time'
import { createTrend } from './trend'

const PAUSE = 'M5.5 3.5v9M10.5 3.5v9'

/**
 * What has a use for the space bar itself. A slider has none, and neither has a radio button that is
 * chosen already. Both keep the focus after a click, and the space bar must still pause then.
 */
const USES_SPACE = [
  'button',
  'input:not([type="range"], [type="radio"]:checked)',
  'select',
  'textarea',
  'a[href]',
  'summary',
  '[contenteditable]',
  '[role="dialog"]',
  'dialog',
].join()

/** The simulated time, how fast it goes, and what the rooms did in the last 24 hours of it. */
export function createTimeBar(store: Store, refused: (reason: string) => void): HTMLElement {
  const control = new TimeControl((command) => store.commands.send(command), refused)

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

  addEventListener('keydown', (event) => {
    if (event.key !== ' ' || event.repeat || event.ctrlKey || event.altKey || event.metaKey) return
    if (event.target instanceof Element && event.target.closest(USES_SPACE)) return
    event.preventDefault()
    control.togglePause()
  })

  store.subscribe(() => {
    const { building, status } = store
    for (const button of [pause, ...speeds.map((it) => it.button)]) {
      button.disabled = status !== 'running'
    }
    if (!building) return

    control.follow(building.mode)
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
    others.hidden = !now.tooFastForOthers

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
    html('div', { class: 'pace' }, measured, pace, others),
    html(
      'div',
      { class: 'rooms' },
      html('h2', {}, 'Rooms, last 24 h ', temperature),
      trend.element,
    ),
  )
}

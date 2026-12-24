import type { Recording } from '../../shared/api'
import type { Replay } from '../state/replay'
import type { Store } from '../state/store'
import { html, setText } from './dom'
import {
  changesIn,
  formatDuration,
  formatMoment,
  formatPeriod,
  timeAfter,
} from './recordings-in-words'

/**
 * What the page has more of while a recording is shown: `banner` says over the 3D view that it is one
 * and leads back to the building, and `timeline` jumps to any time in it.
 */
export function createReplayBar(
  store: Store,
  replay: Replay,
): { banner: HTMLElement; timeline: HTMLElement } {
  const name = html('span', { class: 'name' })
  const period = html('span')
  const what = html('div', {}, html('b', {}, 'Recording'), name, period)
  const back = html('button', { type: 'button', class: 'main-action' }, 'Back to the building')
  back.addEventListener('click', () => {
    replay.close()
  })
  // It is always there, because a screen reader only tells what changes inside a status.
  const banner = html('div', { class: 'replay-banner', role: 'status' })
  const inBanner = [what, back]

  const slider = html('input', {
    type: 'range',
    step: 'any',
    'aria-label': 'Time in the recording',
  })
  const marks = html('div', { class: 'marks', 'aria-hidden': 'true' })
  const [passed, length] = [html('span'), html('span')]
  const timeline = html(
    'div',
    { class: 'timeline', hidden: '' },
    html('div', { class: 'track' }, marks, slider),
    html('p', {}, passed, html('span', { class: 'hint' }, 'Marks show changes'), length),
  )
  slider.addEventListener('input', () => {
    void replay.jump(slider.valueAsNumber)
    show()
  })
  slider.addEventListener('keydown', (event) => {
    const { recording } = replay
    const steps = STEPS[event.key]
    if (!recording || steps === undefined) return
    event.preventDefault()
    // So that a day does not need thousands of keys.
    const step = Math.max(recording.interval, (recording.last - recording.first) / 100)
    void replay.jump(replay.seconds + steps * step)
    show()
  })

  let shown: Recording | undefined
  function begin(recording: Recording): void {
    const { first, last, model } = recording
    slider.min = String(first)
    slider.max = String(last)
    marks.replaceChildren(
      ...changesIn(recording).map((share) => {
        const mark = html('i')
        mark.style.setProperty('--at', String(share))
        return mark
      }),
    )
    setText(name, model.name)
    setText(period, formatPeriod(timeAfter(model.start, first), timeAfter(model.start, last)))
    setText(length, formatDuration(last - first))
    banner.replaceChildren(...inBanner)
  }

  function show(): void {
    const { recording, seconds } = replay
    if (!recording) return
    const { first, last, model } = recording
    slider.valueAsNumber = seconds
    const share = last > first ? (seconds - first) / (last - first) : 1
    slider.style.setProperty('--share', `${String(share * 100)}%`)
    slider.setAttribute('aria-valuetext', formatMoment(timeAfter(model.start, seconds)))
    setText(passed, formatDuration(seconds - first))
  }

  store.subscribe(() => {
    const recording = store.status === 'replay' ? replay.recording : undefined
    document.body.classList.toggle('is-replay', recording !== undefined)
    timeline.hidden = !recording
    if (recording !== shown) {
      shown = recording
      if (recording) begin(recording)
      else banner.replaceChildren()
    }
    show()
  })

  return { banner, timeline }
}

/** How far each key goes, in steps. */
const STEPS: Partial<Record<string, number>> = {
  ArrowLeft: -1,
  ArrowDown: -1,
  ArrowRight: 1,
  ArrowUp: 1,
  PageDown: -10,
  PageUp: 10,
  Home: -Infinity,
  End: Infinity,
}

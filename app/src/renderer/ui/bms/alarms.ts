import type { Alarm } from '../../../shared/bms-api'
import { html, setText } from '../dom'
import type { Context, Screen } from './screen'
import { formatMoment } from './words'

/** The alarm list, the newest first. */
export function createAlarms({ feed, send }: Context): Screen {
  const list = html('ul', { class: 'alarms' })
  const none = html('p', { class: 'muted' }, 'No alarms.')
  // An alarm keeps its line, so that the focus stays where it is when another one comes.
  const lines = new Map<string, ReturnType<typeof createLine>>()

  function createLine(id: string) {
    const mark = html('i')
    const text = html('b')
    const details = html('small')
    const button = html('button', { type: 'button' }, 'Acknowledge')
    const seen = html('span', { class: 'muted' }, 'Acknowledged')
    let isBeingSent = false
    button.addEventListener('click', () => {
      isBeingSent = true
      button.disabled = true
      void send({ type: 'acknowledge', alarm: id }, 'The alarm').finally(() => {
        isBeingSent = false
      })
    })
    const element = html('li', {}, mark, html('div', {}, text, details), button, seen)
    const show = (
      { state, priority, since_ms, refusal, ...alarm }: Alarm,
      zone: 'utc' | 'computer',
    ) => {
      const isOver = state === 'back-to-normal'
      element.classList.toggle('over', isOver)
      mark.className = `state-mark ${priority === 'high' ? 'bad' : 'warning'}`
      setText(text, alarm.text)
      const parts = [formatMoment(since_ms, zone), isOver ? 'back to normal' : 'still active']
      if (refusal) parts.push(`the device refused the acknowledge: ${refusal}`)
      setText(details, parts.join(', '))
      button.ariaLabel = `Acknowledge: ${alarm.text}`
      button.hidden = state === 'acknowledged'
      button.disabled = isBeingSent || feed.status !== 'running'
      seen.hidden = !button.hidden
    }
    return { element, show }
  }

  return {
    element: html('div', {}, none, list),
    update: ({ alarms, project }) => {
      none.hidden = alarms.length > 0
      for (const [id, { element }] of lines) {
        if (alarms.some((alarm) => alarm.id === id)) continue
        element.remove()
        lines.delete(id)
      }
      for (const alarm of alarms) {
        let line = lines.get(alarm.id)
        if (!line) {
          line = createLine(alarm.id)
          lines.set(alarm.id, line)
          list.prepend(line.element)
        }
        line.show(alarm, project.time_zone)
      }
    },
  }
}

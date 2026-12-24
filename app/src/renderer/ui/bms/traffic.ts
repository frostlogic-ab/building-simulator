import type { Request } from '../../../shared/bms-api'
import { html } from '../dom'
import type { Known } from './feed'
import { requestInWords } from './requests'
import type { Context, Screen } from './screen'

/** How often the list changes, in milliseconds, so that it can be read at a high speed too. */
const READABLE = 250

/** The last requests of the BMS with their answers, the newest first. */
export function createTraffic({ feed }: Context): Screen {
  const none = html('p', { class: 'muted' }, 'The BMS has not asked anything yet.')
  const list = html('ol', { class: 'traffic' })
  const element = html(
    'div',
    {},
    html(
      'p',
      { class: 'muted' },
      'What the BMS sends and receives. Each device answers from its own address.',
    ),
    none,
    list,
  )
  let shown: readonly Request[] | undefined
  let timer: ReturnType<typeof setTimeout> | undefined

  function show({ requests, project }: Known): void {
    if (requests === shown || timer !== undefined) return
    shown = requests
    none.hidden = requests.length > 0
    list.replaceChildren(...requests.map((it) => createLine(it, project)).reverse())
    timer = setTimeout(() => {
      timer = undefined
      // The user may have gone to another screen, which has its own list when they come back.
      if (feed.known && element.isConnected) show(feed.known)
    }, READABLE)
  }
  return { element, update: show }
}

function createLine(request: Request, project: Known['project']): HTMLElement {
  const { time, device, request: asked, answer, hasFailed } = requestInWords(request, project)
  const protocol = project.devices.find(({ id }) => id === request.device)?.protocol ?? ''
  return html(
    'li',
    {},
    html('time', {}, time),
    html('i', { class: `protocol-dot ${protocol}`, 'aria-hidden': 'true' }),
    html('b', {}, device),
    html('code', {}, asked, ' ', html('span', { class: hasFailed ? 'failed' : '' }, answer)),
  )
}

import type { Change } from '../../../shared/start-api'
import { html, setText } from '../dom'

/** As long as it takes to fade, in milliseconds. See start.css. */
const FADE = 250

const WORDS: Record<Change['kind'], string> = { opening: 'Opening', closing: 'Closing' }

/** The picture that covers the page while another building opens. */
export interface Opening {
  readonly element: HTMLElement
  readonly show: (change: Change) => void
  /** The building can be seen now. */
  readonly done: () => void
}

export function createOpening(): Opening {
  const what = html('small')
  const name = html('b')
  const element = html(
    'div',
    { id: 'opening', role: 'status', hidden: '' },
    html('p', {}, what, ' ', name),
    html('i', { 'aria-hidden': 'true' }),
  )
  let timer: ReturnType<typeof setTimeout> | undefined
  return {
    element,
    show: (change) => {
      clearTimeout(timer)
      setText(what, WORDS[change.kind])
      setText(name, change.name)
      element.classList.remove('done')
      element.hidden = false
    },
    done: () => {
      element.classList.add('done')
      clearTimeout(timer)
      timer = setTimeout(() => {
        element.hidden = true
        setText(what, '')
        setText(name, '')
      }, FADE)
    },
  }
}

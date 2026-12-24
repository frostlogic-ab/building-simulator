import type { BuildingsApi } from '../../../shared/start-api'
import { html, icon } from '../dom'
import { createChoice } from './choice'

const CLOSE = 'M4 4l8 8M12 4l-8 8'

/** The list of buildings over the building that is open. `button` opens and closes it. */
export function createChooser(buildings: BuildingsApi, button: HTMLButtonElement): HTMLElement {
  const close = html(
    'button',
    { type: 'button', class: 'close', 'aria-label': 'Close' },
    icon(CLOSE),
  )
  const closeWithFocus = (): void => {
    show(false)
    button.focus()
  }
  const choice = createChoice(buildings, close, closeWithFocus)
  const element = html(
    'div',
    { id: 'chooser', role: 'dialog', 'aria-label': 'Building templates', tabindex: '-1' },
    choice.element,
  )

  function show(isOpen: boolean): void {
    element.hidden = !isOpen
    button.setAttribute('aria-expanded', String(isOpen))
    if (!isOpen) return
    void choice.show()
    element.focus()
  }
  button.setAttribute('aria-haspopup', 'dialog')
  button.setAttribute('aria-controls', element.id)
  show(false)

  button.addEventListener('click', () => {
    show(element.hidden === true)
  })
  close.addEventListener('click', closeWithFocus)
  addEventListener(
    'keydown',
    (event) => {
      if (event.key !== 'Escape' || element.hidden || event.defaultPrevented) return
      // It only closes this, and not what is selected behind it.
      event.preventDefault()
      closeWithFocus()
    },
    { capture: true },
  )
  addEventListener('pointerdown', ({ target }) => {
    if (element.hidden || !(target instanceof Node)) return
    if (!element.contains(target) && !button.contains(target)) show(false)
  })
  return element
}

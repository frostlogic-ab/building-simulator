import { html, icon } from '../ui/dom'

const CAMERA = 'M2 4h9v8H2zM11 7l3-2v6l-3-2'

/** The button that opens the film view. The film view turns it on as soon as it can be opened. */
export const createFilmButton = (): HTMLButtonElement =>
  html(
    'button',
    { type: 'button', class: 'film-button', disabled: '', 'aria-label': 'Film view' },
    icon(CAMERA),
    html('span', {}, 'Film view'),
  )

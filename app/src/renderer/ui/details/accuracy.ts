import { DEVIATIONS } from '../../../shared/links'
import { html } from '../dom'

/** From the 3D design: who learns from this must know how far to trust it. */
export const createAccuracyNote = (): HTMLElement =>
  html(
    'p',
    { class: 'muted accuracy' },
    'Refrigeration is the least accurate part of the simulation. ',
    html(
      'a',
      { href: DEVIATIONS, target: '_blank', rel: 'noreferrer' },
      'See the published deviations',
    ),
  )

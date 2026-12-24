import { cssGradient, SCALES, type ScaleName } from '../flows/scales'
import { html } from './dom'
import { formatNumber } from './format'
import type { SystemId } from './systems'
import type { View } from './view'

const SCALE_OF: Partial<Record<SystemId, ScaleName>> = { air: 'air', heat: 'water', temp: 'room' }

/** What the colours of the chosen system mean. */
export function createLegend(view: View): HTMLElement {
  const legend = html('div', { class: 'legend' })

  function show(): void {
    const name = SCALE_OF[view.system]
    if (name) {
      const { from, to } = SCALES[name]
      const colours = html('i', { class: 'scale', 'aria-hidden': 'true' })
      // The same colours as in the 3D view, from the same place.
      colours.style.background = cssGradient(name)
      legend.replaceChildren(
        colours,
        html('span', {}, formatNumber(from)),
        html('span', { class: 'visually-hidden' }, ' to '),
        html('span', {}, `${formatNumber(to)} °C`),
      )
    } else if (view.system === 'net') {
      legend.replaceChildren(html('span', { class: 'protocol' }, 'Modbus TCP'))
    } else {
      legend.replaceChildren()
    }
  }

  view.subscribe(show)
  show()
  return legend
}

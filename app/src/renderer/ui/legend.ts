import { html } from './dom'
import type { SystemId } from './systems'
import type { View } from './view'

interface Scale {
  /** The colours are in style.css. */
  readonly colours: 'air' | 'water' | 'room'
  readonly from: string
  readonly to: string
}

const SCALES: Partial<Record<SystemId, Scale>> = {
  air: { colours: 'air', from: '−10', to: '26 °C' },
  heat: { colours: 'water', from: '20', to: '95 °C' },
  temp: { colours: 'room', from: '0', to: '26 °C' },
}

/** What the colours of the chosen system mean. */
export function createLegend(view: View): HTMLElement {
  const legend = html('div', { class: 'legend' })

  function show(): void {
    const scale = SCALES[view.system]
    if (scale) {
      const { colours, from, to } = scale
      legend.replaceChildren(
        html('i', { class: `scale scale-${colours}`, 'aria-hidden': 'true' }),
        html('span', {}, from),
        html('span', { class: 'visually-hidden' }, ' to '),
        html('span', {}, to),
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

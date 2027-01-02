import { hasRefrigerant, typeOf } from '../equipment/type'
import { REFRIGERANT, type RefrigerantState } from '../flows/refrigerant'
import { canPassCriticalPoint } from '../flows/saturation'
import { cssGradient, type Scale, SCALES, type ScaleName } from '../flows/scales'
import type { Store } from '../state/store'
import { PROTOCOLS } from './details/network'
import { html } from './dom'
import { formatNumber } from './format'
import type { SystemId } from './systems'
import type { View } from './view'

const SCALE_OF: Partial<Record<SystemId, ScaleName>> = {
  air: 'air',
  heat: 'water',
  cool: 'water',
  water: 'water',
  temp: 'room',
}
/** Tap water has the colours of all water, and is never as hot as that for heating. */
const SHOWN: Partial<Record<SystemId, Pick<Scale, 'from' | 'to'>>> = {
  water: { from: 5, to: 60 },
  cool: { from: 5, to: 22 },
}

/**
 * The states of the refrigerant, each with its colour in the 3D view. The one above the critical point is
 * only there in a building with a refrigerant that gets there.
 */
const refrigerant = (canPass: boolean): HTMLElement[] =>
  (Object.keys(REFRIGERANT) as RefrigerantState[])
    .filter((state) => canPass || state !== 'supercritical')
    .map((state) => {
      const { name, colour } = REFRIGERANT[state]
      const dot = html('i', { class: 'state-dot', 'aria-hidden': 'true' })
      dot.style.background = `#${colour.getHexString()}`
      return html('span', { class: 'state' }, dot, name)
    })

/** What the colours of the chosen system mean. */
export function createLegend(store: Store, view: View): HTMLElement {
  const legend = html('div', { class: 'legend' })
  let shown = ''

  const canPass = () =>
    (store.building?.refrigerant_circuits ?? []).some((it) => canPassCriticalPoint(it.designation))
  /** Whether what the user looks at has refrigerant in it. Only that is then in colour. */
  const isRefrigerated = () =>
    view.selected?.kind === 'equipment' &&
    store.building !== undefined &&
    hasRefrigerant(typeOf(store.building.model, view.selected.id))

  /** Only when it has changed: a new list each time would be read out again. */
  function update(): void {
    const key = [view.system, canPass(), isRefrigerated()].join()
    if (key === shown) return
    shown = key
    show()
  }

  function show(): void {
    if (isRefrigerated()) {
      legend.replaceChildren(...refrigerant(canPass()))
      return
    }
    const name = SCALE_OF[view.system]
    if (name) {
      const { from, to } = SHOWN[view.system] ?? SCALES[name]
      const colours = html('i', { class: 'scale', 'aria-hidden': 'true' })
      // The same colours as in the 3D view, from the same place.
      colours.style.background = cssGradient(name, { from, to })
      legend.replaceChildren(
        colours,
        html('span', {}, formatNumber(from)),
        html('span', { class: 'visually-hidden' }, ' to '),
        html('span', {}, `${formatNumber(to)} °C`),
      )
      if (view.system === 'cool') legend.prepend(...refrigerant(canPass()))
    } else if (view.system === 'el') {
      const text = 'Each pulse is a symbol. Direction and strength follow the calculated power.'
      legend.replaceChildren(html('span', {}, text))
    } else if (view.system === 'net') {
      const protocols = Object.entries(PROTOCOLS).map(([id, name]) =>
        html('span', {}, html('i', { class: `protocol-dot ${id}`, 'aria-hidden': 'true' }), name),
      )
      legend.replaceChildren(...protocols)
    } else {
      legend.replaceChildren()
    }
  }

  view.subscribe(update)
  store.subscribe(update)
  update()
  return legend
}

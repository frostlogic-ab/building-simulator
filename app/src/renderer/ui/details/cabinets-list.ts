import { cssGoodsGradient } from '../../flows/scales'
import type { Building } from '../../state/building'
import { html, setText } from '../dom'
import type { Selection } from '../view'
import { cabinetsInWords, type Listed } from './cabinets'
import type { Tab } from './rows'

/** How many are seen before the user wants to see them all. */
const FIRST = 5

interface Row {
  readonly button: HTMLButtonElement
  update(it: Listed): void
}

/** What the colours of the goods in the 3D view mean. */
function createScale(): HTMLElement {
  const colours = html('i', { 'aria-hidden': 'true' })
  colours.style.background = cssGoodsGradient()
  const ends = ['Cold goods', 'Too warm'].map((text) => html('span', {}, text))
  return html('p', { class: 'goods-scale' }, colours, ...ends)
}

function createRow({ id, name, code }: Listed, select: (selection: Selection) => void): Row {
  const light = html('i', { 'aria-hidden': 'true' })
  const [note, goods] = [html('small'), html('b')]
  // In a store, the name on the cabinet itself often starts with its code.
  const label = name.startsWith(code) ? name : `${code} ${name}`
  const button = html('button', { type: 'button' }, light, html('span', {}, label), ' ', note)
  button.append(' ', goods)
  button.addEventListener('click', () => {
    select({ kind: 'equipment', id })
  })
  return {
    button,
    update: (it) => {
      light.className = it.light
      setText(note, `${it.state}, ${it.note}`)
      setText(goods, it.goods)
    },
  }
}

/** All that keeps goods cold, and first the one whose goods are nearest to their limit. */
export function createCabinetsList(select: (selection: Selection) => void): Tab {
  const count = html('small')
  const rows = html('div', { class: 'list' })
  const more = html('button', { type: 'button', class: 'more', 'aria-expanded': 'false' })
  const title = html('h3', {}, 'Cabinets, nearest to their limit first', ' ', count)
  const element = html('section', { class: 'cabinets' }, title, createScale(), rows, more)
  const made = new Map<string, Row>()
  let isLong = false
  let newest: Building | undefined

  /** Keeps the keyboard where it was when a line gets another place. */
  function putInOrder(buttons: readonly HTMLButtonElement[]): void {
    const before = [...rows.children]
    if (before.length === buttons.length && before.every((it, i) => it === buttons[i])) return
    const active = document.activeElement
    rows.replaceChildren(...buttons)
    if (active instanceof HTMLElement && active !== document.activeElement && rows.contains(active))
      active.focus({ preventScroll: true })
  }

  function show(building: Building): void {
    newest = building
    const all = cabinetsInWords(building)
    element.hidden = all.length === 0
    const warm = all.filter(({ isTooWarm }) => isTooWarm).length
    setText(count, warm > 0 ? `${String(warm)} too warm` : '')
    more.hidden = all.length <= FIRST
    setText(more, isLong ? 'Show fewer cabinets' : `Show all ${String(all.length)} cabinets`)
    putInOrder(
      (isLong ? all : all.slice(0, FIRST)).map((it) => {
        const row = made.get(it.id) ?? createRow(it, select)
        made.set(it.id, row)
        row.update(it)
        return row.button
      }),
    )
  }
  more.addEventListener('click', () => {
    isLong = !isLong
    more.setAttribute('aria-expanded', String(isLong))
    if (newest) show(newest)
  })

  return { elements: [element], update: show }
}

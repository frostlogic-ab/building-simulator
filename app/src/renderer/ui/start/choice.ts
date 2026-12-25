import type { BuildingsApi, Choice } from '../../../shared/start-api'
import { html, icon, svg } from '../dom'
import { cardsOf, rowsOf, type Card, type Row } from './cards'
import { createOptionsForm } from './options-form'
import './start.css'

const HOUSE = 'M2.5 8 8 3l5.5 5M4 7v6h8V7'
const BACK = 'M10 4 6 8l4 4'

/** Everything that can be opened: templates, recent buildings, and any other folder. */
export interface ChoiceView {
  readonly element: HTMLElement
  /** Shows the list, and reads it again. Settles when it is up to date. */
  readonly show: () => Promise<void>
}

/**
 * The list of buildings, and the options of the template that the user has chosen in it. `close` is
 * the button that closes it, if it has one. `done` hears that the user wants what is open already.
 */
export function createChoice(
  buildings: BuildingsApi,
  close?: HTMLButtonElement,
  done?: () => void,
): ChoiceView {
  const element = html('div', { class: 'choose' })
  let known: Choice | undefined
  let shown = ''
  let isInList = true

  /** Nothing else can be chosen until it is clear what came of this. */
  async function open(task: () => Promise<void>): Promise<void> {
    const { activeElement } = document
    element.inert = true
    try {
      await task()
    } finally {
      element.inert = false
      if (activeElement instanceof HTMLElement) activeElement.focus()
    }
  }

  function createCard(card: Card, copiesIn: string): HTMLElement {
    const button = html(
      'button',
      { type: 'button', class: 'card' },
      createPicture(card.picture),
      html('b', {}, card.name),
      html('small', {}, card.text),
      ...openNow(card.isOpen),
    )
    button.addEventListener('click', () => {
      showOptions(card, copiesIn)
    })
    return html('li', {}, button)
  }

  function createRow(row: Row): HTMLElement {
    const button = html(
      'button',
      { type: 'button', class: 'row', title: row.folder },
      createPicture(row.picture),
      html('span', {}, html('b', {}, row.name), ' ', html('small', {}, row.text)),
      ...(row.isOpen ? openNow(true) : [html('small', {}, row.when)]),
    )
    button.addEventListener('click', () => {
      if (row.isOpen) done?.()
      else void open(() => buildings.openRecent(row.folder))
    })
    return html('li', {}, button)
  }

  function createCards(title: string, cards: readonly Card[], copiesIn: string): HTMLElement[] {
    if (cards.length === 0) return []
    const items = cards.map((it) => createCard(it, copiesIn))
    return [html('h3', {}, title), html('ul', { class: 'cards' }, ...items)]
  }

  function showList(): void {
    isInList = true
    const other = html('button', { type: 'button', class: 'side-action' }, 'Open…')
    other.title = 'Open the folder of a building. It begins from its start'
    other.addEventListener('click', () => void open(buildings.browse))
    const title = createTitle(
      'Building templates',
      'You get a copy of your own. A building that you leave keeps its state.',
    )
    if (!known) {
      element.replaceChildren(title, html('p', { class: 'muted' }, 'Looking for buildings…'))
      return
    }
    const { copiesIn, problems } = known
    const rows = rowsOf(known, new Date()).map(createRow)
    element.replaceChildren(
      title,
      html(
        'div',
        { class: 'lists' },
        html(
          'section',
          {},
          ...createCards('Ready-made', cardsOf(known, false), copiesIn),
          ...createCards('Your own templates', cardsOf(known, true), copiesIn),
          ...problems.map((it) => html('p', { class: 'note' }, `A template has a mistake: ${it}`)),
        ),
        html(
          'section',
          {},
          html('div', { class: 'heading' }, html('h3', {}, 'Recent buildings'), other),
          rows.length > 0
            ? html('ul', { class: 'rows' }, ...rows)
            : html('p', { class: 'muted' }, 'Buildings that you have opened will be here.'),
        ),
      ),
    )
  }

  function showOptions({ template, name, text, picture }: Card, copiesIn: string): void {
    isInList = false
    const back = html(
      'button',
      { type: 'button', class: 'back', 'aria-label': 'Back to the buildings' },
      icon(BACK),
    )
    back.addEventListener('click', () => {
      showList()
      const cards = [...element.querySelectorAll<HTMLElement>('.card')]
      cards.find((it) => it.querySelector('b')?.textContent === name)?.focus()
    })
    const { form, button } = createOptionsForm(template, copiesIn, (options) =>
      open(() => buildings.startFromTemplate(template.id, options)),
    )
    element.replaceChildren(
      createTitle(name, text, back),
      html('div', { class: 'chosen' }, createPicture(picture), form),
    )
    // Enter is then enough to start it as it is.
    button.focus({ preventScroll: true })
  }

  function createTitle(name: string, text: string, back?: HTMLElement): HTMLElement {
    return html(
      'div',
      { class: 'title' },
      ...(back ? [back] : []),
      html('div', {}, html('h2', {}, name), html('p', {}, text)),
      ...(close ? [close] : []),
    )
  }

  return {
    element,
    show: async () => {
      showList()
      const found = await buildings.choice()
      const text = JSON.stringify(found)
      if (text === shown) return
      shown = text
      known = found
      // The user may have gone on with what was known before.
      if (isInList) showList()
    },
  }
}

const openNow = (isOpen: boolean) => (isOpen ? [html('em', {}, 'Open now')] : [])

/** The picture of a building, or a drawing when it has none. The name is beside it. */
function createPicture(address: string | null): Element {
  if (address === null) {
    return html(
      'span',
      { class: 'picture' },
      svg(
        'svg',
        { class: 'icon', viewBox: '0 0 16 16', 'aria-hidden': 'true' },
        svg('path', { d: HOUSE }),
      ),
    )
  }
  return html('img', { class: 'picture', src: address, alt: '' })
}

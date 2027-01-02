import type { Building } from '../../state/building'
import type { Store } from '../../state/store'
import type { Changes } from '../changes'
import { html, icon, setText } from '../dom'
import type { NetworkAccess } from '../network-access'
import { createPhDiagram } from '../ph-diagram'
import type { Placement } from '../placement'
import { isSame, type Selection, type View } from '../view'
import { createCabinetsList } from './cabinets-list'
import { createConnectionChoices } from './connection-choices'
import { createMissedDevices } from './missed-devices'
import { createNetworkTab } from './network-tab'
import { createEquipmentTour } from '../tour-list'
import { createBuildingPage, createEquipmentPage, createRoomPage, type Page } from './pages'
import { createPlaceActions } from './place-actions'
import { createProgramTab } from './program-tab'
import { Trends } from './trends'
import './details.css'

const CLOSE = 'm4 4 8 8M12 4l-8 8'

/** How often the values change, in milliseconds, so that they can be read. */
const READABLE = 180

/**
 * What the panel on the right says about the whole building, a room or a piece of equipment, and
 * what can be changed there. `placement` moves and removes equipment. `access` lets other computers
 * connect. `say` tells the user something in a sentence. `tour` starts the tour of the building.
 */
export function createDetails(
  store: Store,
  view: View,
  changes: Changes,
  placement: Placement,
  access: NetworkAccess,
  say: (text: string) => void,
  tour: HTMLElement,
): HTMLElement {
  const trends = new Trends()
  const code = html('p', { class: 'code' })
  const title = html('h2')
  const place = html('p', { class: 'muted' })
  const close = html(
    'button',
    { type: 'button', class: 'close', 'aria-label': 'Close and show the whole building' },
    icon(CLOSE),
  )
  close.addEventListener('click', () => {
    view.selected = null
  })
  const head = html('div', { class: 'head' }, html('div', {}, code, title, place), close)
  const content = html('div', { class: 'content' })
  const element = html('aside', { id: 'right', 'aria-label': 'Details' }, head, content)

  let shown: Selection | null | undefined
  let page: Page | undefined
  let timer: ReturnType<typeof setTimeout> | undefined
  let isLate = false

  const select = (selection: Selection | null) => {
    view.selected = selection
  }
  function createPage(selection: Selection | null): Page {
    if (selection?.kind === 'equipment') {
      const program = createProgramTab(selection.id, store, say)
      const network = createNetworkTab(
        selection.id,
        store,
        changes,
        access.createSetting(),
        say,
        (device, protocol) => placement.isUsedByBms(device, protocol),
      )
      const place = createPlaceActions(
        selection.id,
        placement,
        createConnectionChoices(selection.id, placement),
      )
      const diagram = createPhDiagram(selection.id, view)
      const tourOfIt = createEquipmentTour(selection.id, view)
      return createEquipmentPage(
        selection.id,
        trends,
        select,
        changes,
        program,
        network,
        place,
        diagram,
        tourOfIt,
      )
    }
    if (selection) return createRoomPage(selection.id, trends, select, changes)
    const missed = createMissedDevices(placement)
    const cabinets = createCabinetsList(select)
    return createBuildingPage(changes, missed, cabinets, access.createSetting(), tour)
  }

  function show(building: Building): void {
    if (!page || shown === undefined || !isSame(shown, view.selected)) {
      // The button that was pressed goes away with its page.
      const hadFocus = element.contains(document.activeElement)
      shown = view.selected
      page = createPage(shown)
      content.replaceChildren(...page.elements)
      close.hidden = shown === null
      if (hadFocus) page.body.focus({ preventScroll: true })
    }
    const heading = page.update(building)
    // It has just been taken away. The 3D view then goes back to the whole building.
    if (!heading) return
    if (view.takeProgramWish()) page.showProgram?.()
    setText(code, heading.code)
    setText(title, heading.title)
    setText(place, heading.place)
    code.hidden = heading.code === ''
    page.body.setAttribute('aria-label', `Details of ${heading.name}`)
  }

  function showSoon(): void {
    if (timer !== undefined) {
      isLate = true
      return
    }
    isLate = false
    if (store.building) show(store.building)
    timer = setTimeout(() => {
      timer = undefined
      if (isLate) showSoon()
    }, READABLE)
  }

  store.subscribe(() => {
    if (!store.building) return
    // The film view and a tour hide the charts, and put the building back.
    if (view.isBorrowed) return
    trends.add(store.building, store.past)
    showSoon()
  })
  view.subscribe(() => {
    if (store.building) show(store.building)
  })
  return element
}

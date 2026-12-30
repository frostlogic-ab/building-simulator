import type { AddressList } from '../../shared/bms-api'
import { createBms } from './bms'
import type { BmsFeed } from './bms/feed'
import type { BmsList } from './bms-list'
import { listed } from './details/words'
import { html } from './dom'
import type { View } from './view'

/**
 * The place of the BMS screens. `run` starts or stops the BMS, `list` is of the devices in its project,
 * `say` tells the user something, and `tour` starts the tour of the BMS.
 */
export function createBmsScreen(
  view: View,
  feed: BmsFeed,
  run: (on: boolean) => Promise<void>,
  list: BmsList,
  say: (text: string) => void,
  tour: HTMLElement,
): HTMLElement {
  const close = () => {
    view.screen = 'building'
  }
  const addDevices = async (found: readonly AddressList[]) => {
    const devices = found.map((it) => {
      return { id: it.device, protocol: it.protocol, addressList: JSON.stringify(it, null, 2) }
    })
    const added = await list.add(devices)
    const names = found.filter(({ device }) => added.includes(device)).map(({ name }) => name)
    if (names.length > 0) say(`The BMS now has ${listed(names)} among its devices.`)
  }
  const { elements, setVisible } = createBms(feed, { run, close, addDevices, say })
  const screen = html(
    'section',
    { id: 'bms', 'aria-label': 'Building management system' },
    ...elements,
    html('div', { class: 'bms-tour' }, tour),
  )
  const show = () => {
    screen.hidden = view.screen !== 'bms'
    setVisible(!screen.hidden)
  }
  view.subscribe(show)
  show()
  return screen
}

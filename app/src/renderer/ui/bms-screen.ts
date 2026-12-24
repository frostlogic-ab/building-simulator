import { createBms } from './bms'
import type { BmsFeed } from './bms/feed'
import { html } from './dom'
import type { View } from './view'

/** The place of the BMS screens. `run` starts or stops the BMS, and `say` tells the user something. */
export function createBmsScreen(
  view: View,
  feed: BmsFeed,
  run: (on: boolean) => Promise<void>,
  say: (text: string) => void,
): HTMLElement {
  const close = () => {
    view.screen = 'building'
  }
  const { elements, setVisible } = createBms(feed, { run, close, say })
  const screen = html(
    'section',
    { id: 'bms', 'aria-label': 'Building management system' },
    ...elements,
  )
  const show = () => {
    screen.hidden = view.screen !== 'bms'
    setVisible(!screen.hidden)
  }
  view.subscribe(show)
  show()
  return screen
}

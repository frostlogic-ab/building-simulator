import type { Store } from '../state/store'
import type { BmsFeed } from './bms/feed'
import { createBmsScreen } from './bms-screen'
import { html } from './dom'
import { createProblem } from './problem'
import { createSystemsList } from './systems-list'
import { createTimeBar } from './time-bar'
import { createTopBar } from './top-bar'
import type { View } from './view'

/** How long a message stays, in milliseconds. */
const MESSAGE_TIME = 6000

/**
 * The frame around the 3D view: a bar at the top, the systems on the left and time at the bottom.
 * The 3D view belongs in `stage`, which fills the window behind them. Its padding is the room that
 * they take. `runBms` starts or stops the BMS.
 */
export function createFrame(
  store: Store,
  view: View,
  restart: () => void,
  feed: BmsFeed,
  runBms: (on: boolean) => Promise<void>,
): { elements: HTMLElement[]; stage: HTMLElement } {
  const stage = html('main', { id: 'view' })
  const message = html('div', { class: 'message', role: 'status' })
  let timer: ReturnType<typeof setTimeout> | undefined
  const say = (text: string) => {
    message.textContent = text
    clearTimeout(timer)
    timer = setTimeout(() => {
      message.textContent = ''
    }, MESSAGE_TIME)
  }

  // A click with the mouse does not move the focus to the button. The space bar then still pauses,
  // also right after a click on a speed.
  addEventListener('mousedown', (event) => {
    if (event.target instanceof Element && event.target.closest('button')) event.preventDefault()
  })

  const elements = [
    createTopBar(store, view, feed),
    createSystemsList(store, view),
    stage,
    createBmsScreen(view, feed, runBms, say),
    createTimeBar(store, (reason) => {
      say(`The speed was not changed: ${reason}.`)
    }),
    createProblem(store, restart),
    message,
  ]
  return { elements, stage }
}

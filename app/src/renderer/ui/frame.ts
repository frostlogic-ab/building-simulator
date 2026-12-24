import type { Store } from '../state/store'
import type { BmsFeed } from './bms/feed'
import { createBmsScreen } from './bms-screen'
import { createDetails } from './details/panel'
import { html } from './dom'
import { createPermission } from './permission'
import { createProblem } from './problem'
import { createPrograms } from './programs-panel'
import { createSystemsList } from './systems-list'
import { createTimeBar } from './time-bar'
import { createTopBar } from './top-bar'
import type { View } from './view'

/** How long a message stays, in milliseconds. */
const MESSAGE_TIME = 6000

/**
 * The frame around the 3D view: a bar at the top, the systems on the left, details on the right and
 * time at the bottom. The 3D view belongs in `stage`, which fills the window behind them. Its padding
 * is the room that they take. What it has to set goes in `side`, below the systems. `runBms` starts
 * or stops the BMS.
 */
export function createFrame(
  store: Store,
  view: View,
  restart: () => void,
  allowProgram: (equipment: string, fingerprint: string) => void,
  feed: BmsFeed,
  runBms: (on: boolean) => Promise<void>,
): { elements: HTMLElement[]; stage: HTMLElement; side: HTMLElement } {
  const stage = html('main', { id: 'view' })
  const side = html('div', { id: 'left' })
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

  const systems = createSystemsList(store, view)
  const programs = createPrograms(store, (reason) => {
    say(`The program was not started or stopped: ${reason}.`)
  })
  systems.append(programs.list)
  side.append(systems)

  const elements = [
    createTopBar(store, view, feed),
    side,
    stage,
    createDetails(store, view, say),
    programs.card,
    createBmsScreen(view, feed, runBms, say),
    createTimeBar(store, (reason) => {
      say(`The speed was not changed: ${reason}.`)
    }),
    createProblem(store, restart),
    createPermission(store, allowProgram),
    message,
  ]
  return { elements, stage, side }
}

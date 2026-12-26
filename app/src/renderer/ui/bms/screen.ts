import type { AddressList, Command } from '../../../shared/bms-api'
import type { BmsFeed, Known } from './feed'

/** One of the screens. It is made anew when the BMS knows another building. */
export interface Screen {
  readonly element: HTMLElement
  /** Shows what the BMS knows now. Only called while the user can see the screen. */
  readonly update: (known: Known) => void
}

export interface Context {
  readonly feed: BmsFeed
  /** Sends a command, and tells the user when the BMS refuses it. `what` was not changed then. */
  readonly send: (command: Command, what: string) => Promise<void>
  /**
   * Adds devices that the BMS has found to its project, or replaces how it reaches those that it has.
   * It then starts again. The user is told what came of it.
   */
  readonly addDevices: (devices: readonly AddressList[]) => Promise<void>
}

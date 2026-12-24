import type { Command } from '../../shared/api'
import type { Building } from '../state/building'
import type { Outcome } from '../state/commands'
import type { Store } from '../state/store'
import { changesFrom } from './details/building'
import type { Hint } from './details/hints'
import type { View } from './view'

/** Tells the user something for a short time, with a button if there is something to do. */
export type Say = (text: string, action?: { name: string; run: () => void }) => void

/** Every change that the user makes in the building goes through here. */
export class Changes {
  readonly #store: Store
  readonly #view: View
  readonly #say: Say

  constructor(store: Store, view: View, say: Say) {
    this.#store = store
    this.#view = view
    this.#say = say
  }

  /** The newest moment of the building. */
  get building(): Building | undefined {
    return this.#store.building
  }

  /** Whether nothing can be changed, because a recording is shown. */
  get areOff(): boolean {
    return this.#store.status === 'replay'
  }

  /** Sends a change to the core. Says what to look for, or why it was refused. */
  async make(command: Command, hint?: Hint): Promise<Outcome> {
    const outcome = await this.#store.commands.send(command)
    if (!outcome.accepted) this.#say(`Nothing was changed: ${outcome.reason}.`)
    else if (hint) this.#tell(hint)
    return outcome
  }

  /** Takes back the last change of the user, and says which one that was. */
  async undo(): Promise<void> {
    const known = this.building?.activity.length ?? 0
    const outcome = await this.#store.commands.send({ type: 'undo' })
    if (!outcome.accepted) {
      this.#say(`Nothing was undone: ${outcome.reason}.`)
      return
    }
    // The next state is the first that has it in the activity list.
    const stop = this.#store.subscribe(() => {
      stop()
      const { building } = this
      const undone = building && changesFrom(building, known).find((it) => it.isUndo)
      this.#say(undone ? `Undone: ${undone.what}, ${undone.values}` : 'Undone')
    })
  }

  #tell({ text, watch }: Hint): void {
    const mode = this.building?.mode
    if (!watch || (mode?.type === 'fast' && mode.speed >= watch.speed)) {
      this.#say(text)
      return
    }
    const { speed, system } = watch
    this.#say(text, {
      name: `Watch at ${String(speed)}×`,
      run: () => {
        this.#view.system = system
        void this.make({ type: 'set-mode', mode: { type: 'fast', speed } })
      },
    })
  }
}

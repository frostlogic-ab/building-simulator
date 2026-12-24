import type { SystemId } from './systems'

/** A piece of equipment or a room, by its id in the building file. */
export interface Selection {
  readonly kind: 'equipment' | 'room'
  readonly id: string
}

export const isSame = (a: Selection | null | undefined, b: Selection | null | undefined): boolean =>
  a?.kind === b?.kind && a?.id === b?.id

/** What the user has chosen to look at. The building itself knows nothing of it. */
export class View {
  #system: SystemId = 'all'
  #screen: 'building' | 'bms' = 'building'
  #selected: Selection | null = null
  readonly #listeners = new Set<() => void>()

  /** The system that is highlighted in the building. */
  get system(): SystemId {
    return this.#system
  }

  /** A system goes through the whole building, so nothing is selected any more. */
  set system(system: SystemId) {
    if (system === this.#system && !this.#selected) return
    this.#system = system
    this.#selected = null
    this.#tell()
  }

  get screen(): 'building' | 'bms' {
    return this.#screen
  }

  set screen(screen: 'building' | 'bms') {
    if (screen === this.#screen) return
    this.#screen = screen
    if (screen === 'bms') this.#selected = null
    this.#tell()
  }

  /** What the camera looks at and shows the inside of. `null` is the whole building. */
  get selected(): Selection | null {
    return this.#selected
  }

  set selected(selected: Selection | null) {
    if (isSame(selected, this.#selected)) return
    this.#selected = selected
    if (selected) this.#screen = 'building'
    this.#tell()
  }

  /** Calls `listener` after each change. Gives back how to stop that. */
  subscribe(listener: () => void): () => void {
    this.#listeners.add(listener)
    return () => this.#listeners.delete(listener)
  }

  #tell(): void {
    for (const listener of this.#listeners) listener()
  }
}

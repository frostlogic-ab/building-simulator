import type { SystemId } from './systems'

/** What the user has chosen to look at. The building itself knows nothing of it. */
export class View {
  #system: SystemId = 'all'
  #screen: 'building' | 'bms' = 'building'
  readonly #listeners = new Set<() => void>()

  /** The system that is highlighted in the building. */
  get system(): SystemId {
    return this.#system
  }

  set system(system: SystemId) {
    if (system === this.#system) return
    this.#system = system
    this.#tell()
  }

  get screen(): 'building' | 'bms' {
    return this.#screen
  }

  set screen(screen: 'building' | 'bms') {
    if (screen === this.#screen) return
    this.#screen = screen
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

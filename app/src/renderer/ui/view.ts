import type { SystemId } from './systems'

/** A piece of equipment or a room, by its id in the building file. */
export interface Selection {
  readonly kind: 'equipment' | 'room'
  readonly id: string
}

export const isSame = (a: Selection | null | undefined, b: Selection | null | undefined): boolean =>
  a?.kind === b?.kind && a?.id === b?.id

/** Equipment that the user is about to put somewhere. */
export interface Placing {
  /** Its type in the library. */
  readonly type: string
  /** Which one of its type, when the library has several. */
  readonly version?: string
  /** The id of the piece that is moved. A new one has none yet. */
  readonly moving?: string
}

/** What the user has chosen to look at. The building itself knows nothing of it. */
export class View {
  #system: SystemId = 'all'
  #screen: 'building' | 'bms' = 'building'
  #selected: Selection | null = null
  #pointed: { part: string; within: Selection | null } | null = null
  #placing: Placing | null = null
  #topFloor: number | null = null
  #isFrontClosed = false
  #wantsProgram = false
  #isFilming = false
  #isTouring = false
  #tourStop: { index: number; within: Selection | null } | null = null
  readonly #listeners = new Set<() => void>()

  /** The system that is highlighted in the building. */
  get system(): SystemId {
    return this.#system
  }

  /** A system goes through the whole building, so nothing is selected any more. */
  set system(system: SystemId) {
    if (system === this.#system && !this.#selected && !this.#placing) return
    this.#system = system
    this.#selected = null
    this.#placing = null
    this.#tell()
  }

  get screen(): 'building' | 'bms' {
    return this.#screen
  }

  set screen(screen: 'building' | 'bms') {
    if (screen === this.#screen) return
    this.#screen = screen
    if (screen === 'bms') this.#selected = this.#placing = null
    this.#tell()
  }

  /** What the camera looks at and shows the inside of. `null` is the whole building. */
  get selected(): Selection | null {
    return this.#selected
  }

  set selected(selected: Selection | null) {
    if (isSame(selected, this.#selected)) return
    this.#selected = selected
    if (selected) {
      this.#screen = 'building'
      this.#placing = null
    }
    this.#tell()
  }

  /**
   * The part that the user points at in what is selected, such as `chiller-1/compressor`: in the picture,
   * or in a diagram of it. The other one then shows it too.
   */
  get pointedPart(): string | null {
    const pointed = this.#pointed
    return pointed && pointed.within === this.#selected ? pointed.part : null
  }

  set pointedPart(part: string | null) {
    if (part === this.pointedPart) return
    this.#pointed = part === null ? null : { part, within: this.#selected }
    this.#tell()
  }

  /** Selects a piece of equipment to look at the program that runs it. */
  showProgram(equipment: string): void {
    this.#wantsProgram = true
    const before = this.#selected
    this.selected = { kind: 'equipment', id: equipment }
    if (isSame(before, this.#selected)) this.#tell()
  }

  /** Whether the program of what is selected was asked for. It says so once. */
  takeProgramWish(): boolean {
    const wants = this.#wantsProgram
    this.#wantsProgram = false
    return wants
  }

  /** What follows the pointer until the user has chosen its place. `null` most of the time. */
  get placing(): Placing | null {
    return this.#placing
  }

  /** The whole building is then shown. Whatever else the user looks at ends it. */
  set placing(placing: Placing | null) {
    if (placing === this.#placing) return
    this.#placing = placing
    if (placing) {
      this.#system = 'all'
      this.#screen = 'building'
      this.#selected = null
    }
    this.#tell()
  }

  /** The highest floor in the picture, where 0 is the lowest one. `null` is all with the roof. */
  get topFloor(): number | null {
    return this.#topFloor
  }

  set topFloor(floor: number | null) {
    if (floor === this.#topFloor) return
    this.#topFloor = floor
    this.#tell()
  }

  /** Whether the side of the building towards the user has its wall. */
  get isFrontClosed(): boolean {
    return this.#isFrontClosed
  }

  set isFrontClosed(isClosed: boolean) {
    if (isClosed === this.#isFrontClosed) return
    this.#isFrontClosed = isClosed
    this.#tell()
  }

  /** Whether the film view is open. It then decides what the building shows. */
  get isFilming(): boolean {
    return this.#isFilming
  }

  set isFilming(isFilming: boolean) {
    if (isFilming === this.#isFilming) return
    this.#isFilming = isFilming
    this.#tell()
  }

  /** Whether a tour of the building goes on. It then decides what the building shows. */
  get isTouring(): boolean {
    return this.#isTouring
  }

  set isTouring(isTouring: boolean) {
    if (isTouring === this.#isTouring) return
    this.#isTouring = isTouring
    this.#tell()
  }

  /**
   * Whether the building only shows something, in a film or a tour, and goes back to how it was after
   * it. What happens in the meantime is not to be remembered.
   */
  get isBorrowed(): boolean {
    return this.#isFilming || this.#isTouring
  }

  /** The stop of the tour of the selected equipment that the camera is at. `null` without a tour. */
  get tourStop(): number | null {
    const stop = this.#tourStop
    return stop?.within === this.#selected ? stop.index : null
  }

  set tourStop(index: number | null) {
    if (index === this.tourStop) return
    this.#tourStop = index === null ? null : { index, within: this.#selected }
    this.#tell()
  }

  /** Remembers what the user looks at. Call what it gives back to show that again. */
  remember(): () => void {
    const { system, topFloor, isFrontClosed, selected, screen } = this
    return () => {
      this.system = system
      this.topFloor = topFloor
      this.isFrontClosed = isFrontClosed
      this.selected = selected
      this.screen = screen
    }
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

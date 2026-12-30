import { captionNow } from '../film/captions'
import type { Building } from '../state/building'

/** How often a tour looks whether it is time for the next stop, in milliseconds. */
const INTERVAL = 100

/** What a tour says at a stop, and how long it stays there. It comes from a file. */
export interface Stop {
  readonly title: string
  readonly text: string
  readonly duration_s: number
}

/** What a tour is shown on. */
export interface TourScreen {
  /** The tour has come to this stop. */
  arrive(index: number): void
  /** It plays now, or it waits. */
  changed(isPlaying: boolean): void
  /** It is over, or it was ended. */
  ended(): void
}

/**
 * Goes from stop to stop, by itself while it plays. Before it begins, and when it is over, it is at
 * none. It knows nothing of the time but what `tick` tells it.
 */
export class TourPlayer {
  readonly #screen: TourScreen
  #stops: readonly Stop[]
  #index: number | null = null
  #isPlaying = false
  #seconds = 0

  constructor(stops: readonly Stop[], screen: TourScreen) {
    this.#stops = stops
    this.#screen = screen
  }

  get stops(): readonly Stop[] {
    return this.#stops
  }

  /** The stop that it is at, or `null`. */
  get index(): number | null {
    return this.#index
  }

  get isPlaying(): boolean {
    return this.#isPlaying
  }

  /** How long it has been playing at this stop, in seconds. */
  get seconds(): number {
    return this.#seconds
  }

  /** Goes on from where it is, or begins. */
  play(): void {
    if (this.#isPlaying || this.#stops.length === 0) return
    this.#isPlaying = true
    this.#screen.changed(true)
    if (this.#index === null) this.go(0)
  }

  pause(): void {
    if (!this.#isPlaying) return
    this.#isPlaying = false
    this.#screen.changed(false)
  }

  /** Goes to a stop, and plays on from there if it plays. */
  go(index: number): void {
    if (!this.#stops[index]) return
    this.#index = index
    this.#seconds = 0
    this.#screen.arrive(index)
  }

  /** After the last stop it is over. */
  next(): void {
    const next = this.#index === null ? 0 : this.#index + 1
    if (next < this.#stops.length) this.go(next)
    else this.end()
  }

  back(): void {
    if (this.#index !== null) this.go(Math.max(0, this.#index - 1))
  }

  end(): void {
    if (this.#index === null) return
    this.#index = null
    this.#isPlaying = false
    this.#seconds = 0
    this.#screen.ended()
  }

  /** So many seconds have passed. */
  tick(seconds: number): void {
    const stop = this.#stops[this.#index ?? -1]
    if (!stop || !this.#isPlaying) return
    this.#seconds += seconds
    if (this.#seconds >= stop.duration_s) this.next()
  }
}

/** Calls `tick` with the seconds that have passed, until the function that it gives back is called. */
export function keepTime(tick: (seconds: number) => void): () => void {
  let last = performance.now()
  const timer = setInterval(() => {
    const now = performance.now()
    const passed = (now - last) / 1000
    last = now
    tick(passed)
  }, INTERVAL)
  return () => {
    clearInterval(timer)
  }
}

/**
 * The text of a stop with the values of the building now. In the tour of a piece of equipment,
 * `{supply-air}` is a point of `equipment`. Otherwise it is written as in a caption of the film view.
 */
export function textNow(text: string, building: Building, equipment?: string): string {
  const whole =
    equipment === undefined
      ? text
      : text.replace(/\{([^{}/]+)\}/g, (_, name: string) => `{${equipment}/${name}}`)
  return captionNow(whole, building)
    .map((piece) => piece.text)
    .join('')
}

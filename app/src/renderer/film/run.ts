import type { ClockMode, ShotAction } from '../../shared/api'
import type { Outcome } from '../state/commands'
import type { Replay } from '../state/replay'
import type { Store } from '../state/store'

/** What happens in the building while it is filmed: it runs, or a recording of it is played. */
export interface Run {
  /** Remembers how everything is now, and stops the time. The reason says why it cannot. */
  enter(): Promise<Outcome>
  /** Puts everything back as it was at that moment. The time stands still. */
  back(): Promise<Outcome>
  /** Lets the time go at this speed, or stops it with 0. */
  go(speed: number): Promise<Outcome>
  /** Does what a shot asks for. A recording cannot be changed, so nothing happens there. */
  act(action: Exclude<ShotAction, { type: 'show' }>): Promise<Outcome>
  /** Puts everything back, and lets the time go as it did before. */
  leave(): Promise<Outcome>
}

const modeAt = (speed: number): ClockMode => {
  if (speed <= 0) return { type: 'paused' }
  return speed === 1 ? { type: 'live' } : { type: 'fast', speed }
}

const DONE: Outcome = { accepted: true }

/** The building that runs. The core keeps the moment, and goes back to it. */
export class LiveRun implements Run {
  readonly #store: Store
  #mode: ClockMode = { type: 'paused' }

  constructor(store: Store) {
    this.#store = store
  }

  async enter(): Promise<Outcome> {
    const { building, commands } = this.#store
    // A clock that has just taken one step stands still. The same order would take another one.
    if (building && building.mode.type !== 'step') this.#mode = building.mode
    const paused = await this.go(0)
    if (!paused.accepted) return paused
    const kept = await commands.send({ type: 'keep-moment' })
    if (!kept.accepted) await commands.send({ type: 'set-mode', mode: this.#mode })
    return kept
  }

  back(): Promise<Outcome> {
    return this.#return(true)
  }

  go(speed: number): Promise<Outcome> {
    return this.#store.commands.send({ type: 'set-mode', mode: modeAt(speed) })
  }

  act(action: Exclude<ShotAction, { type: 'show' }>): Promise<Outcome> {
    return this.#store.commands.send(action)
  }

  async leave(): Promise<Outcome> {
    const back = await this.#return(false)
    await this.#store.commands.send({ type: 'set-mode', mode: this.#mode })
    return back
  }

  async #return(keep: boolean): Promise<Outcome> {
    // So that it is still at that moment when everyone sees it.
    const paused = await this.go(0)
    if (!paused.accepted) return paused
    return this.#store.commands.send({ type: 'return-to-moment', keep })
  }
}

/**
 * A recording. Each shot begins at the time that was shown when the film view was opened, or at the
 * beginning when the recording was over.
 */
export class ReplayRun implements Run {
  readonly #store: Store
  readonly #replay: Replay
  #mode: ClockMode = { type: 'paused' }
  /** Where the recording was when the film view was opened. */
  #before = 0
  /** Where each shot begins. */
  #seconds = 0

  constructor(store: Store, replay: Replay) {
    this.#store = store
    this.#replay = replay
  }

  /** So many simulated seconds of the recording come after a shot has begun. */
  get left(): number {
    return (this.#replay.recording?.last ?? this.#seconds) - this.#seconds
  }

  enter(): Promise<Outcome> {
    this.#mode = this.#store.building?.mode ?? this.#mode
    const { recording, seconds } = this.#replay
    this.#before = seconds
    // At its end nothing is left to be filmed, and playing begins it again.
    this.#seconds = recording && seconds >= recording.last ? recording.first : seconds
    return this.go(0)
  }

  back(): Promise<Outcome> {
    return this.#jump(this.#seconds)
  }

  go(speed: number): Promise<Outcome> {
    this.#replay.setMode(modeAt(speed))
    return Promise.resolve(DONE)
  }

  act(): Promise<Outcome> {
    return Promise.resolve(DONE)
  }

  async leave(): Promise<Outcome> {
    await this.#jump(this.#before)
    this.#replay.setMode(this.#mode)
    return DONE
  }

  async #jump(to: number): Promise<Outcome> {
    this.#replay.setMode({ type: 'paused' })
    await this.#replay.jump(to)
    return DONE
  }
}

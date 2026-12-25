import type { Shot, ShotAction, ShotView } from '../../shared/api'
import { type View as CameraView, viewAlong, type Waypoint } from '../scene/camera'
import type { Outcome } from '../state/commands'
import type { Run } from './run'
import { lengthOf, pathOf } from './shots'

/** What the player shows its shots on. */
export interface Screen {
  /** Covers the picture, or uncovers it, and waits until that is done. */
  cover(isCovered: boolean): Promise<void>
  /** Highlights and cuts open what the shot wants. With `atOnce`, nothing fades. */
  show(view: ShotView | undefined, atOnce: boolean): void
  /** Puts the camera there. */
  look(view: CameraView): void
  /** Something else is played, or it was paused. */
  changed(): void
  /** Something could not be done. The reason is for the user. */
  failed(reason: string): void
}

/**
 * Plays shots one after the other, and from the beginning after the last one. Before each shot the
 * building goes back to how it was, so that a shot always shows the same.
 */
export class Player {
  readonly #run: Run
  readonly #screen: Screen
  #shots: readonly Shot[]
  #index = 0
  /** Whose picture it is, until the next one has begun behind the cover. */
  #shown: Shot | undefined
  #path: Waypoint[] = []
  /** Since the shot began, in seconds of the film. */
  #seconds = 0
  /** How many events of the shot have happened, in the order of their times. */
  #done = 0
  #isPlaying = true
  /** Whether the picture is covered, or is about to be, on the way to a shot. */
  #isBetween = true
  /** Another one for each shot that is begun, so that a slow one cannot come after the next. */
  #begun = 0
  /** Hears that the last shot is over, instead of the player beginning the next one. */
  #ended: (() => void) | undefined

  constructor(shots: readonly Shot[], run: Run, screen: Screen) {
    this.#shots = shots
    this.#run = run
    this.#screen = screen
  }

  get shots(): readonly Shot[] {
    return this.#shots
  }

  get index(): number {
    return this.#index
  }

  get shot(): Shot | undefined {
    return this.#shots[this.#index]
  }

  /**
   * The shot in the picture. On the way to another one, that is still the shot from before, until
   * the picture is covered.
   */
  get shown(): Shot | undefined {
    return this.#shown
  }

  get isPlaying(): boolean {
    return this.#isPlaying
  }

  /** How far the shot has come, in seconds. */
  get seconds(): number {
    return this.#seconds
  }

  /**
   * Begins a shot. The one after the last is the first. With `ended`, only this shot is played, and
   * that is called when it is over. A `still` shot waits at its beginning.
   */
  async begin(index: number, options: { ended?: () => void; still?: boolean } = {}): Promise<void> {
    const count = this.#shots.length
    if (count === 0) return
    const begun = ++this.#begun
    const isOld = () => begun !== this.#begun
    this.#isBetween = true
    this.#isPlaying = !options.still
    this.#ended = options.ended
    this.#index = ((index % count) + count) % count
    this.#screen.changed()
    await this.#screen.cover(true)
    if (isOld()) return
    const back = await this.#run.back()
    if (isOld()) return
    if (!back.accepted) this.#screen.failed(back.reason)

    this.#start()
    if (this.#isPlaying) await this.#carryOn()
    if (isOld()) return
    this.#isBetween = false
    this.#screen.changed()
    await this.#screen.cover(false)
  }

  /** Goes on from the next frame, or stands still with the time of the building. */
  async setPlaying(isPlaying: boolean): Promise<void> {
    if (isPlaying === this.#isPlaying) return
    this.#isPlaying = isPlaying
    this.#screen.changed()
    // Whoever begins a shot asks for its speed.
    if (this.#isBetween) return
    if (isPlaying) await this.#carryOn()
    else this.#tell(await this.#run.go(0))
  }

  /** Plays on for so many seconds. Call it before each frame. */
  tick(seconds: number): void {
    const { shot } = this
    if (!shot || this.#isBetween || !this.#isPlaying) return
    this.#seconds += seconds
    this.#screen.look(viewAlong(this.#path, this.#seconds))
    const due = eventsOf(shot).filter(({ at_s: at }) => at <= this.#seconds)
    for (const { action } of due.slice(this.#done)) this.#act(action)
    this.#done = due.length
    if (this.#seconds < lengthOf(shot)) return
    const ended = this.#ended
    if (ended) {
      this.stop()
      ended()
    } else void this.begin(this.#index + 1)
  }

  /**
   * Takes other shots, for example after a change of one. What is played goes on until it ends.
   * `index` is where that shot is now, if it has moved.
   */
  setShots(shots: readonly Shot[], index = this.#index): void {
    this.#shots = shots
    this.#index = Math.min(index, Math.max(shots.length - 1, 0))
    if (!this.#isBetween) this.#shown = this.shot
    this.#screen.changed()
  }

  /** Nothing happens any more, whatever was about to. */
  stop(): void {
    this.#begun += 1
    this.#isBetween = true
    this.#isPlaying = false
    this.#ended = undefined
  }

  #start(): void {
    const { shot } = this
    if (!shot) return
    this.#shown = shot
    this.#path = pathOf(shot)
    this.#seconds = 0
    this.#done = 0
    this.#screen.show(shot.view, true)
    this.#screen.look(viewAlong(this.#path, 0))
    this.#screen.changed()
  }

  async #carryOn(): Promise<void> {
    this.#tell(await this.#run.go(this.shot?.speed ?? 1))
    // It may have been paused in the meantime.
    if (!this.#isPlaying) await this.#run.go(0)
  }

  #act(action: ShotAction): void {
    if (action.type === 'show') {
      this.#screen.show(action.view, false)
      return
    }
    void this.#run.act(action).then((outcome) => {
      this.#tell(outcome)
    })
  }

  #tell(outcome: Outcome): void {
    if (!outcome.accepted) this.#screen.failed(outcome.reason)
  }
}

const eventsOf = ({ events = [] }: Shot) => events.toSorted((a, b) => a.at_s - b.at_s)

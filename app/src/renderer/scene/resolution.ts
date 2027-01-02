/**
 * A frame that takes longer than this many milliseconds is slow. That is 36 per second, so that the picture
 * stays above 30 also when something else needs the computer for a moment.
 */
const SLOW = 28
/** A frame that takes less than this leaves room for more pixels. */
const FAST = 20
/** Between the two, more pixels are likely too much. So that time counts for less, and they are tried later. */
const DOUBTFUL = 1 / 3
const SMALLEST = 0.4
/** Enough frames to judge. On a very slow computer a few must do, or it would take minutes. */
const FRAMES = 30
const FEWEST_FRAMES = 4
const LONGEST_WAIT = 1500
/** Smooth for this many milliseconds before a sharper picture is tried again. */
const FIRST_PATIENCE = 10_000
/** Fewer pixels should make a frame at least this much shorter, as a share of what it took. */
const WORTHWHILE = 0.95
/** When a frame takes so many times as long as when fewer pixels did not help, they may help now. */
const WORSE = 1.2

/**
 * Finds the resolution that this computer can draw smoothly, as a share of the full one. It goes
 * down when frames are slow. After a while it tries one step up again, because something else may
 * have kept the computer busy. It waits twice as long each time that was too much.
 *
 * When fewer pixels do not make the frames shorter, something else limits them, such as a screen that
 * shows 30 pictures per second, or a slow processor. The picture then gets its pixels back, and while
 * the frames take no longer than that limit, it also tries to go up.
 */
export class Resolution {
  scale = 1
  private frames: number[] = []
  /** For how long the frames were not slow, or as fast as the limit allows. */
  private steadyFor = 0
  private patience = FIRST_PATIENCE
  private isTrying = false
  /** The last step, until it is known what it did. */
  private step: { from: number; typical: number; patience: number } | null = null
  /** How long a frame takes whatever the number of pixels, or 0 while that is not known. */
  private limit = 0
  /** For how long no lower scale is tried, because it did not help. */
  private holdFor = 0
  private patienceToLower = FIRST_PATIENCE

  /** Takes the duration of one frame in milliseconds. Gives true when `scale` has changed. */
  add(duration: number): boolean {
    this.frames.push(duration)
    const total = this.frames.reduce((sum, frame) => sum + frame, 0)
    const enough =
      this.frames.length >= FRAMES || (this.frames.length >= FEWEST_FRAMES && total >= LONGEST_WAIT)
    if (!enough) return false

    // The mean of the middle half, so that a single hitch does not count. A screen shows a new picture at
    // fixed times, so a frame of 25 ms looks like one of 17 and then one of 33.
    const quarter = Math.floor(this.frames.length / 4)
    const middle = this.frames.toSorted((a, b) => a - b).slice(quarter, -quarter)
    const typical = middle.reduce((sum, frame) => sum + frame, 0) / middle.length
    this.frames = []
    this.holdFor -= total
    const before = this.scale
    this.judge(typical, total)
    return this.scale !== before
  }

  private judge(typical: number, total: number): void {
    const { step } = this
    this.step = null
    if (step && typical > SLOW) {
      const wentDown = step.from > this.scale
      if (wentDown && typical > WORTHWHILE * step.typical) {
        this.goBack(step)
        this.limit = typical
        this.holdFor = this.patienceToLower
        this.patienceToLower *= 2
        return
      }
      if (!wentDown && this.limit > 0 && WORTHWHILE * typical > this.limit) {
        this.goBack(step)
        this.patience *= 2
        this.isTrying = false
        return
      }
    }
    if (step && step.from > this.scale) this.patienceToLower = FIRST_PATIENCE
    // Frames that are much shorter than the limit show that it is gone.
    if (typical < WORTHWHILE * this.limit) this.limit = 0
    // Nothing lower can be tried here, so this may as well be the limit.
    if (typical > SLOW && this.scale <= SMALLEST && typical > WORSE * this.limit) {
      this.limit = typical
      this.steadyFor = 0
    }

    if (typical < FAST || WORTHWHILE * typical <= this.limit) this.steadyFor += total
    else if (typical <= SLOW) this.steadyFor += total * DOUBTFUL
    else this.steadyFor = 0
    const isHeld = this.holdFor > 0 && typical < WORSE * this.limit
    if (typical > SLOW && !isHeld && this.scale > SMALLEST) this.goDown(typical)
    else if (this.steadyFor >= this.patience) this.goUp(typical)
  }

  private goDown(typical: number): void {
    this.step = { from: this.scale, typical, patience: this.patience }
    if (this.isTrying) this.patience *= 2
    this.isTrying = false
    // The time follows the number of pixels, so its root follows the scale.
    const share = Math.min(0.9, Math.max(0.5, Math.sqrt(SLOW / typical)))
    this.scale = Math.max(SMALLEST, this.scale * share)
  }

  private goUp(typical: number): void {
    this.steadyFor = 0
    // Smooth for so long with all pixels: a slow moment after this says nothing about the last try.
    this.isTrying = this.scale < 1
    if (!this.isTrying) this.patience = FIRST_PATIENCE
    else this.step = { from: this.scale, typical, patience: this.patience }
    this.scale = Math.min(1, this.scale / 0.85)
  }

  private goBack({ from, patience }: { from: number; patience: number }): void {
    this.scale = from
    this.patience = patience
  }

  /** Forgets the last frames, for example after the window was hidden. */
  restart(): void {
    this.frames = []
    this.steadyFor = 0
  }
}

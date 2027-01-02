/**
 * A frame that takes longer than this many milliseconds is slow. That is 36 per second, so that the picture
 * stays above 30 also when something else needs the computer for a moment.
 */
const SLOW = 28
/** A frame that takes less than this leaves room for more pixels. */
const FAST = 20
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
 * shows 30 pictures per second, or a slow processor. The picture then gets its pixels back.
 */
export class Resolution {
  scale = 1
  private frames: number[] = []
  private smoothFor = 0
  private patience = FIRST_PATIENCE
  private isTrying = false
  /** The step down that was made last, until it is known whether it helped. */
  private step: { scale: number; typical: number; patience: number } | null = null
  /** How long a frame took when fewer pixels did not help, and how long that counts. */
  private useless = { typical: 0, left: 0 }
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
    this.smoothFor = typical < FAST ? this.smoothFor + total : 0
    this.useless.left -= total
    const before = this.scale
    const { step: last } = this
    this.step = null
    if (last && typical > SLOW && typical > WORTHWHILE * last.typical) {
      this.scale = last.scale
      this.patience = last.patience
      this.useless = { typical, left: this.patienceToLower }
      this.patienceToLower *= 2
      return true
    }
    if (last) this.patienceToLower = FIRST_PATIENCE
    const isUseless = this.useless.left > 0 && typical < WORSE * this.useless.typical
    if (typical > SLOW && isUseless) return false
    if (typical > SLOW && this.scale > SMALLEST) {
      this.step = { scale: this.scale, typical, patience: this.patience }
      if (this.isTrying) this.patience *= 2
      this.isTrying = false
      // The time follows the number of pixels, so its root follows the scale.
      const step = Math.min(0.9, Math.max(0.5, Math.sqrt(SLOW / typical)))
      this.scale = Math.max(SMALLEST, this.scale * step)
    } else if (this.smoothFor >= this.patience) {
      this.smoothFor = 0
      // Smooth for so long with all pixels: a slow moment after this says nothing about the last try.
      this.isTrying = this.scale < 1
      if (!this.isTrying) this.patience = FIRST_PATIENCE
      this.scale = Math.min(1, this.scale / 0.85)
    }
    return this.scale !== before
  }

  /** Forgets the last frames, for example after the window was hidden. */
  restart(): void {
    this.frames = []
    this.smoothFor = 0
  }
}

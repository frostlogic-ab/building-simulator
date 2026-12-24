/** A frame that takes longer than this many milliseconds is slow: just under 30 per second. */
const SLOW = 34
/** A frame that takes less than this leaves room for more pixels. */
const FAST = 21
const SMALLEST = 0.4
/** Enough frames to judge. On a very slow computer a few must do, or it would take minutes. */
const FRAMES = 30
const FEWEST_FRAMES = 4
const LONGEST_WAIT = 1500
/** Smooth for this many milliseconds before a sharper picture is tried again. */
const FIRST_PATIENCE = 10_000

/**
 * Finds the resolution that this computer can draw smoothly, as a share of the full one. It goes
 * down when frames are slow. After a while it tries one step up again, because something else may
 * have kept the computer busy. It waits twice as long each time that was too much.
 */
export class Resolution {
  scale = 1
  private frames: number[] = []
  private smoothFor = 0
  private patience = FIRST_PATIENCE
  private isTrying = false

  /** Takes the duration of one frame in milliseconds. Gives true when `scale` has changed. */
  add(duration: number): boolean {
    this.frames.push(duration)
    const total = this.frames.reduce((sum, frame) => sum + frame, 0)
    const enough =
      this.frames.length >= FRAMES || (this.frames.length >= FEWEST_FRAMES && total >= LONGEST_WAIT)
    if (!enough) return false

    // The middle one, so that a single hitch does not count.
    const typical = this.frames.toSorted((a, b) => a - b)[Math.floor(this.frames.length / 2)] ?? 0
    this.frames = []
    this.smoothFor = typical < FAST ? this.smoothFor + total : 0
    const before = this.scale
    if (typical > SLOW) {
      if (this.isTrying) this.patience *= 2
      this.isTrying = false
      // The time follows the number of pixels, so its root follows the scale.
      const step = Math.min(0.9, Math.max(0.5, Math.sqrt(SLOW / typical)))
      this.scale = Math.max(SMALLEST, this.scale * step)
    } else if (this.scale < 1 && this.smoothFor >= this.patience) {
      this.smoothFor = 0
      this.isTrying = true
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

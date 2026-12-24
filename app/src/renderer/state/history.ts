export interface Sample {
  /** Simulated seconds since the start. */
  readonly seconds: number
  readonly value: number
}

/** The simulated time from one sample to the next. */
const INTERVAL = 120
/** How far back it goes: 24 hours. */
export const SPAN = 86_400

/** Remembers how one number went over the last 24 simulated hours. */
export class History {
  #samples: Sample[] = []

  /** The oldest first. */
  get samples(): readonly Sample[] {
    return this.#samples
  }

  /** Takes in the value at this time. Gives whether it became a new sample. */
  add(seconds: number, value: number): boolean {
    // The building can go back to an earlier moment. What came after that will be another future.
    const latest = this.#samples.at(-1)
    if (latest && seconds < latest.seconds) {
      this.#samples = this.#samples.filter((sample) => sample.seconds < seconds)
    } else if (latest && seconds < latest.seconds + INTERVAL) return false
    this.#samples = this.#samples.filter((sample) => sample.seconds >= seconds - SPAN)
    this.#samples.push({ seconds, value })
    return true
  }
}

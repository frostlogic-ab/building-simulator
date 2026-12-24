export interface FrameRates {
  /** Frames divided by the time they took together. */
  averageFps: number
  /** The frame rate during the slowest 1% of the frames: 1 divided by their mean duration. */
  slowest1PercentFps: number
}

/** Frame rates from the duration of each frame in milliseconds. */
export function frameRates(durations: readonly number[]): FrameRates {
  if (durations.length === 0) throw new Error('No frames were measured')
  const fps = (frames: readonly number[]) =>
    (1000 * frames.length) / frames.reduce((sum, duration) => sum + duration, 0)
  const slowestFirst = durations.toSorted((a, b) => b - a)
  const onePercent = Math.max(1, Math.round(durations.length / 100))
  return {
    averageFps: fps(durations),
    slowest1PercentFps: fps(slowestFirst.slice(0, onePercent)),
  }
}

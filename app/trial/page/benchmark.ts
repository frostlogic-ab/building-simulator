import { BENCHMARK_PATH, viewAt } from './camera-path'
import { type FrameRates, frameRates } from './frame-rate'
import type { Stage } from './stage'

export const BENCHMARK_SIZE = { width: 1920, height: 1080 }

export interface BenchmarkLength {
  /** Frames drawn before the measuring starts, so preparing shaders is not measured. */
  warmUpFrames: number
  seconds: number
}

export const FULL_BENCHMARK: BenchmarkLength = {
  warmUpFrames: 120,
  seconds: BENCHMARK_PATH.seconds,
}

const nextFrame = () =>
  new Promise<number>((resolve) => {
    requestAnimationFrame(() => {
      resolve(performance.now())
    })
  })

export interface BenchmarkRun extends FrameRates {
  frames: number
  seconds: number
}

/** Follows the fixed camera path once and measures how long every frame takes. */
export async function runBenchmark(
  stage: Stage,
  length: BenchmarkLength,
  onProgress: (seconds: number) => void,
): Promise<BenchmarkRun> {
  // The warm-up sees the whole path once.
  for (let i = 0; i < length.warmUpFrames; i++) {
    await nextFrame()
    const seconds = (i / length.warmUpFrames) * BENCHMARK_PATH.seconds
    stage.drawView(viewAt(BENCHMARK_PATH, seconds), seconds, 1 / 60)
  }

  const durations: number[] = []
  const start = await nextFrame()
  let last = start
  let shown = -1
  while (last - start < length.seconds * 1000) {
    const seconds = (last - start) / 1000
    stage.drawView(viewAt(BENCHMARK_PATH, seconds), seconds, (durations.at(-1) ?? 16) / 1000)
    if (Math.floor(seconds) !== shown) {
      shown = Math.floor(seconds)
      onProgress(shown)
    }
    const now = await nextFrame()
    durations.push(now - last)
    last = now
  }
  return { ...frameRates(durations), frames: durations.length, seconds: (last - start) / 1000 }
}

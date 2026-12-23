import { BENCHMARK_PATH, viewAt } from './camera-path'
import { type FrameRates, frameRates } from './frame-rate'
import type { Stage } from './stage'

export const BENCHMARK_SIZE = { width: 1920, height: 1080 }

const WARM_UP_FRAMES = 120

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
  onProgress: (seconds: number) => void,
): Promise<BenchmarkRun> {
  // See the whole path once first, so preparing shaders is not measured.
  for (let i = 0; i < WARM_UP_FRAMES; i++) {
    await nextFrame()
    const seconds = (i / WARM_UP_FRAMES) * BENCHMARK_PATH.seconds
    stage.drawView(viewAt(BENCHMARK_PATH, seconds), seconds, 1 / 60)
  }

  const durations: number[] = []
  const start = await nextFrame()
  let last = start
  let shown = -1
  while (last - start < BENCHMARK_PATH.seconds * 1000) {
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

export interface BenchmarkResult {
  averageFps: number
  slowest1PercentFps: number
  resolution: string
  /** The one that drew the frames. */
  graphicsCard: string
  renderer: 'WebGPU' | 'WebGL 2'
  quality: string
  frames: number
  seconds: number
}

/** What the trial page can reach outside its sandbox, as `window.trial`. */
export interface TrialApi {
  /** Writes the result as a JSON file, and gives back where it is. */
  saveBenchmark: (result: BenchmarkResult) => Promise<string>
  /** Writes an MP4 file, and gives back where it is. */
  saveVideo: (video: ArrayBuffer) => Promise<string>
}

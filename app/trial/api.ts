/** What the computer is, for the results. Holds nothing that names the person using it. */
export interface Computer {
  processor: string
  memoryGB: number
  system: string
  graphicsCard: string
}

export interface BenchmarkResult {
  averageFps: number
  slowest1PercentFps: number
  resolution: string
  graphicsCard: string
  renderer: 'WebGPU' | 'WebGL 2'
  quality: string
  frames: number
  seconds: number
}

/** What the trial page can reach outside its sandbox, as `window.trial`. */
export interface TrialApi {
  computer: () => Promise<Computer>
  /** Writes the result as a JSON file, and gives back where it is. */
  saveBenchmark: (result: BenchmarkResult) => Promise<string>
  /** Writes an MP4 file, and gives back where it is. */
  saveVideo: (video: ArrayBuffer) => Promise<string>
}

import { Vector3 } from 'three/webgpu'
import { OrbitControls } from 'three/addons/controls/OrbitControls.js'
import { BENCHMARK_SIZE, FULL_BENCHMARK, runBenchmark } from './benchmark'
import { exportFilm, FILM_SIZE, FULL_FILM } from './film-export'
import type { Quality } from './picture'
import { PIPES, ROOM } from './scene/pipes'
import { Stage } from './stage'
import '@fontsource-variable/familjen-grotesk'
import './style.css'

function find<T extends Element>(selector: string, type: new () => T): T {
  const element = document.querySelector(selector)
  if (!(element instanceof type)) throw new Error(`index.html has no ${selector}`)
  return element
}

const canvas = find('#view', HTMLCanvasElement)
const benchmarkButton = find('#benchmark', HTMLButtonElement)
const exportButton = find('#export', HTMLButtonElement)
const switchButton = find('#switch-renderer', HTMLButtonElement)
const qualityChoice = find('#quality', HTMLFieldSetElement)
const status = find('#status', HTMLElement)

const show = (selector: string, text: string) => {
  find(selector, HTMLElement).textContent = text
}

function showStatus(text: string, kind: 'info' | 'error' = 'info'): void {
  status.dataset['kind'] = kind
  status.textContent = text
}

const FULL_JOBS = {
  benchmark: FULL_BENCHMARK,
  benchmarkSize: BENCHMARK_SIZE,
  film: FULL_FILM,
  filmSize: FILM_SIZE,
}

/**
 * With `?short` in the address: few and small pictures, so the end-to-end test can run both jobs
 * on a computer without a graphics card.
 */
const SHORT_JOBS: typeof FULL_JOBS = {
  benchmark: { warmUpFrames: 2, seconds: 1 },
  benchmarkSize: { width: 320, height: 180 },
  film: { runUpFrames: 2, frames: 12 },
  filmSize: { width: 640, height: 360 },
}

const jobs = new URLSearchParams(location.search).has('short') ? SHORT_JOBS : FULL_JOBS

/** The most pixels the live view draws: as many as the benchmark. */
const LIVE_PIXELS = jobs.benchmarkSize.width * jobs.benchmarkSize.height

function fitWindow(stage: Stage): void {
  const { innerWidth, innerHeight, devicePixelRatio } = window
  const scale = Math.min(devicePixelRatio, Math.sqrt(LIVE_PIXELS / (innerWidth * innerHeight)))
  stage.setSize(Math.round(innerWidth * scale), Math.round(innerHeight * scale))
  show('#resolution', stage.resolution)
}

const chosenQuality = (): Quality =>
  qualityChoice.querySelector<HTMLInputElement>('input:checked')?.value === 'film' ? 'film' : 'live'

/** Draws the room for as long as it is not paused, with the camera in the hands of the user. */
function startLiveView(stage: Stage): { pause: () => void; resume: () => void } {
  const controls = new OrbitControls(stage.camera, canvas)
  stage.camera.position.set(-1.1, 1.85, 4.4)
  controls.target.set(-0.2, 1.55, -3)
  controls.enableDamping = true
  controls.minDistance = 1
  controls.maxDistance = 9
  const lowest = new Vector3(ROOM.left + 0.3, 0.2, ROOM.back + 0.3)
  const highest = new Vector3(ROOM.right - 0.3, ROOM.height - 0.4, ROOM.front - 0.3)

  let paused = false
  const viewpoint = new Vector3()
  let last = performance.now()
  let seconds = 0
  let counted = { frames: 0, since: last }
  const tick = () => {
    if (paused) return
    requestAnimationFrame(tick)
    const now = performance.now()
    const step = Math.min((now - last) / 1000, 0.1)
    last = now
    seconds += step
    controls.update()
    stage.camera.position.clamp(lowest, highest)
    stage.draw(seconds, step, stage.camera.position.distanceTo(controls.target))
    counted.frames++
    if (now - counted.since > 500) {
      show('#frame-rate', `${((counted.frames * 1000) / (now - counted.since)).toFixed(0)} fps`)
      counted = { frames: 0, since: now }
    }
  }
  tick()
  return {
    pause: () => {
      paused = true
      viewpoint.copy(stage.camera.position)
      controls.enabled = false
    },
    resume: () => {
      paused = false
      // The benchmark and the export move the camera along their own paths.
      stage.camera.position.copy(viewpoint)
      controls.enabled = true
      last = performance.now()
      counted = { frames: 0, since: last }
      tick()
    },
  }
}

async function start(): Promise<void> {
  const parameters = new URLSearchParams(location.search)
  const stage = await Stage.create(canvas, parameters.get('renderer') === 'webgl')
  const { graphicsCard, rendererName: renderer } = stage
  const rendererLabel = find('#renderer', HTMLElement)
  rendererLabel.dataset['renderer'] = renderer
  rendererLabel.textContent = `Drawing with ${renderer}`
  show('#graphics-card', graphicsCard)
  show('#pipes', String(PIPES.length))
  switchButton.textContent = renderer === 'WebGPU' ? 'Switch to WebGL' : 'Switch to WebGPU'

  stage.setQuality('live')
  fitWindow(stage)
  const live = startLiveView(stage)
  let busy = false
  window.addEventListener('resize', () => {
    if (!busy) fitWindow(stage)
  })
  qualityChoice.addEventListener('change', () => {
    stage.setQuality(chosenQuality())
  })
  switchButton.addEventListener('click', () => {
    location.search = renderer === 'WebGPU' ? '?renderer=webgl' : ''
  })

  const controls = [benchmarkButton, exportButton, switchButton, qualityChoice]
  const enable = (enabled: boolean) => {
    for (const control of controls) control.disabled = !enabled
  }
  /** Runs a job that needs the stage for itself, and gives it back to the live view after. */
  const run = async (size: { width: number; height: number }, job: () => Promise<string>) => {
    busy = true
    enable(false)
    live.pause()
    stage.setSize(size.width, size.height)
    show('#resolution', stage.resolution)
    try {
      showStatus(await job())
    } catch (error) {
      showStatus(error instanceof Error ? error.message : String(error), 'error')
    }
    stage.setQuality(chosenQuality())
    fitWindow(stage)
    live.resume()
    enable(true)
    busy = false
  }

  benchmarkButton.addEventListener('click', () => {
    void run(jobs.benchmarkSize, async () => {
      const quality = chosenQuality()
      showStatus('Getting ready')
      const result = await runBenchmark(stage, jobs.benchmark, (seconds) => {
        showStatus(`Measuring: ${String(seconds)} of ${String(jobs.benchmark.seconds)} s`)
      })
      const round = (value: number) => Math.round(value * 10) / 10
      const average = round(result.averageFps)
      const slowest = round(result.slowest1PercentFps)
      const file = await window.trial?.saveBenchmark({
        averageFps: average,
        slowest1PercentFps: slowest,
        resolution: stage.resolution,
        graphicsCard,
        renderer,
        quality,
        frames: result.frames,
        seconds: round(result.seconds),
      })
      return `Average ${String(average)} fps, slowest 1% ${String(slowest)} fps. Saved as ${file ?? 'nothing: open this page with npm run trial'}`
    })
  })

  exportButton.addEventListener('click', () => {
    void run(jobs.filmSize, async () => {
      stage.setQuality('film')
      showStatus('Getting ready')
      const started = performance.now()
      const video = await exportFilm(stage, jobs.film, (done) => {
        showStatus(`Drawing frame ${String(done)} of ${String(jobs.film.frames)}`)
      })
      const minutes = ((performance.now() - started) / 60000).toFixed(1)
      const file = await window.trial?.saveVideo(video)
      return `${String(jobs.film.frames)} frames in ${minutes} minutes. Saved as ${file ?? 'nothing: open this page with npm run trial'}`
    })
  })
  enable(true)
}

start().catch((error: unknown) => {
  console.error(error)
  showStatus(`Could not start: ${error instanceof Error ? error.message : String(error)}`, 'error')
})

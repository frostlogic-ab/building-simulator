import type { Shot } from '../../shared/api'
import { html, setText } from '../ui/dom'
import { formatNumber } from '../ui/format'
import { formatDuration, formatSize } from '../ui/recordings-in-words'
import { bitrateOf, framesOf, type VideoFormat } from './export'
import { lengthOf } from './shots'

export interface VideoChoices {
  readonly format: VideoFormat
  /** The places of the shots in the list. */
  readonly shots: readonly number[]
  readonly hasCaptions: boolean
  readonly hasSpeed: boolean
}

export interface ExportPanelParts {
  readonly start: (choices: VideoChoices) => void
  /** Stops the export that runs. */
  readonly cancel: () => void
  readonly close: () => void
}

/** What the panel begins with. */
export interface ToExport {
  readonly shots: readonly Shot[]
  /** So many simulated seconds the recording goes on after each shot begins. `null` without one. */
  readonly recorded: number | null
  readonly hasCaptions: boolean
  readonly hasSpeed: boolean
}

export interface ExportPanel {
  readonly element: HTMLElement
  /** Shows the frame that was drawn last. */
  readonly canvas: HTMLCanvasElement
  open(what: ToExport): void
  close(): void
  /** Shows the progress in place of the choices. */
  begin(name: string): void
  progress(done: number, total: number): void
  /** Shows the choices again, and says what came of the export. */
  end(said: string, isProblem?: boolean): void
}

const SIZES = [
  { name: '4K (3840 × 2160)', size: { width: 3840, height: 2160 } },
  { name: 'Full HD (1920 × 1080)', size: { width: 1920, height: 1080 } },
] as const
const RATES = [60, 30] as const

/** How long it still takes, when `done` of `total` frames have taken so many seconds. */
export function timeLeft(done: number, total: number, seconds: number): string {
  // The first frames say little about the others.
  if (done < 5) return 'Working out how long it takes'
  const left = (seconds / done) * (total - done)
  if (left < 60) return 'Less than a minute left'
  const minutes = Math.round(left / 60)
  if (minutes < 60) return `About ${String(minutes)} ${minutes === 1 ? 'minute' : 'minutes'} left`
  return `About ${String(Math.floor(minutes / 60))} h ${String(minutes % 60)} min left`
}

/** Says which shots need more of the recording than there is. In what is missing, all stands still. */
export function tooShort(shots: readonly Shot[], recorded: number): string {
  const names = shots
    .filter((shot) => lengthOf(shot) * shot.speed > recorded + 1)
    .map(({ name, speed, camera }) => {
      return `“${name}” (${formatDuration(lengthOf({ camera }) * speed)})`
    })
  if (names.length === 0) return ''
  const has = `The recording goes on for ${formatDuration(recorded)} after the moment that is shown`
  return `${has}. That is less than what is needed for ${names.join(', ')}. The building stands still when it ends.`
}

/** Asks what the video is to be like, and then shows how far it has come. */
export function createExportPanel(parts: ExportPanelParts): ExportPanel {
  const button = (name: string, run: () => void, look = '') => {
    const made = html('button', { type: 'button', ...(look && { class: look }) }, name)
    made.addEventListener('click', run)
    return made
  }
  const check = (name: string) => {
    const input = html('input', { type: 'checkbox' })
    return { input, label: html('label', { class: 'check' }, input, html('span', {}, name)) }
  }
  const select = (names: readonly string[]) =>
    html('select', {}, ...names.map((name, at) => html('option', { value: String(at) }, name)))
  const field = (name: string, input: HTMLElement) =>
    html('label', {}, html('span', {}, name), input)

  const heading = html('h2', { tabindex: '-1' }, 'Export video')
  const said = html('p', { class: 'said', role: 'status' })

  // The choices

  const list = html('div', { class: 'shots-to-export', role: 'group', 'aria-label': 'Shots' })
  const size = select(SIZES.map(({ name }) => name))
  const rate = select(RATES.map((it) => `${String(it)} per second`))
  const captions = check('Captions')
  const speed = check('Speed label')
  const sum = html('p', { class: 'sum' })
  const warning = html('p', { class: 'warning' })
  const start = button(
    'Export…',
    () => {
      parts.start(choices())
    },
    'main-action',
  )
  const needsRecording = html(
    'p',
    {},
    'A video is made from a recording, so that it can be filmed again and always shows the same. ' +
      'Leave the film view and press Record. Let the building run, stop the recording and play it. ' +
      'Then open the film view again.',
  )
  const form = html(
    'div',
    { class: 'form' },
    list,
    field('Size', size),
    field('Frames', rate),
    captions.label,
    speed.label,
    sum,
    warning,
  )
  const closeButton = button('Close', parts.close)
  const ask = html('div', { class: 'ask' }, needsRecording, form)
  const actions = html('div', { class: 'actions' }, closeButton, start)

  // The progress

  const canvas = html('canvas', { role: 'img', 'aria-label': 'The frame that was drawn last' })
  const bar = html('progress', { 'aria-label': 'Export' })
  const [frame, left] = [html('span'), html('span')]
  const cancel = button('Cancel', () => {
    cancel.disabled = true
    parts.cancel()
  })
  const work = html(
    'div',
    { class: 'work', hidden: '' },
    canvas,
    bar,
    html('p', {}, frame, left),
    html('div', { class: 'actions' }, cancel),
  )

  const element = html(
    'section',
    { class: 'export', 'aria-label': 'Export video', hidden: '' },
    html('div', { class: 'sheet' }, heading, ask, said, actions, work),
  )

  let shots: readonly Shot[] = []
  let recorded: number | null = null
  let checks: HTMLInputElement[] = []
  let began = 0

  function choices(): VideoChoices {
    return {
      format: {
        size: (SIZES[Number(size.value)] ?? SIZES[0]).size,
        rate: RATES[Number(rate.value)] ?? RATES[0],
      },
      shots: checks.flatMap(({ checked }, at) => (checked ? [at] : [])),
      hasCaptions: captions.input.checked,
      hasSpeed: speed.input.checked,
    }
  }

  function showSum(): void {
    const { format, shots: chosen } = choices()
    const film = chosen.flatMap((at) => shots[at] ?? [])
    const seconds = framesOf(film, format.rate) / format.rate
    const bytes = (seconds * bitrateOf(format)) / 8
    setText(
      sum,
      film.length === 0
        ? 'Choose at least one shot.'
        : `${formatNumber(seconds, 1)} s, at most about ${formatSize(bytes)}`,
    )
    setText(warning, recorded === null ? '' : tooShort(film, recorded))
    start.disabled = film.length === 0
  }
  form.addEventListener('change', showSum)

  return {
    element,
    canvas,
    open: (what) => {
      const names = what.shots.map(({ name }) => name)
      const isSame = names.join('\n') === shots.map(({ name }) => name).join('\n')
      const chosen = isSame ? checks.map(({ checked }) => checked) : []
      ;({ shots, recorded } = what)
      const made = shots.map((shot, at) => {
        const it = check(shot.name)
        it.input.checked = chosen[at] ?? true
        it.label.append(html('small', {}, `${formatNumber(lengthOf(shot), 1)} s`))
        return it
      })
      checks = made.map(({ input }) => input)
      list.replaceChildren(...made.map(({ label }) => label))
      captions.input.checked = what.hasCaptions
      speed.input.checked = what.hasSpeed
      needsRecording.hidden = recorded !== null
      form.hidden = start.hidden = recorded === null
      setText(said, '')
      showSum()
      element.hidden = false
      heading.focus({ preventScroll: true })
    },
    close: () => {
      element.hidden = true
    },
    begin: (name) => {
      setText(heading, `Exporting ${name}`)
      setText(said, '')
      setText(frame, 'Preparing')
      setText(left, '')
      bar.removeAttribute('value')
      cancel.disabled = false
      ask.hidden = actions.hidden = true
      work.hidden = false
      began = performance.now()
      cancel.focus({ preventScroll: true })
    },
    progress: (done, total) => {
      // The first one also had to wait for the light.
      if (done === 1) began = performance.now()
      bar.max = total
      bar.value = done
      setText(frame, `Frame ${formatNumber(done)} of ${formatNumber(total)}`)
      setText(left, timeLeft(done - 1, total - 1, (performance.now() - began) / 1000))
    },
    end: (text, isProblem = false) => {
      setText(heading, 'Export video')
      said.classList.toggle('problem', isProblem)
      ask.hidden = actions.hidden = false
      work.hidden = true
      setText(said, text)
      heading.focus({ preventScroll: true })
    },
  }
}

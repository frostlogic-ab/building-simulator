import type { RecordingInfo } from '../../shared/api'
import type { Replay } from '../state/replay'
import type { Store } from '../state/store'
import type { Say } from './changes'
import { html, icon, setText } from './dom'
import { formatDuration, formatSize, INTERVALS, recordingInWords } from './recordings-in-words'
import type { View } from './view'
import './recordings.css'

const CLOSE = 'M4 4l8 8M12 4l-8 8'
const LIST = 'M6 4h8M6 8h8M6 12h8M2.5 4h.01M2.5 8h.01M2.5 12h.01'
const PLAY = 'M5 3l8 5-8 5z'

/**
 * Records the run and lists the recordings. `control` belongs in the time bar, with the button to
 * record, and `panel` is the list that opens above it. `bms` gives the addresses of the BMS, which a
 * recording names in its activity list.
 */
export function createRecordings(
  store: Store,
  view: View,
  replay: Replay,
  bms: () => ReadonlySet<string>,
  say: Say,
): { control: HTMLElement; panel: HTMLElement } {
  const { commands } = store
  let interval = 1

  // The button

  const time = html('b')
  const size = html('small')
  const record = html(
    'button',
    { type: 'button', class: 'record-button' },
    html('i', { 'aria-hidden': 'true' }),
    html('span', {}, time, size),
  )
  const list = html(
    'button',
    { type: 'button', 'aria-label': 'Recordings', title: 'Recordings', 'aria-expanded': 'false' },
    icon(LIST),
  )
  const control = html(
    'div',
    { class: 'record', role: 'group', 'aria-label': 'Recording' },
    record,
    list,
  )
  /** The file that is being made. */
  let file: string | undefined
  let isBusy = false
  /** The file that was ended because it could not go on. */
  let given: string | undefined
  /** So many addresses of the BMS are known to the recording. */
  let named = 0

  record.addEventListener('click', () => {
    void (file === undefined ? start() : stop())
  })

  async function start(): Promise<void> {
    await busy(async () => {
      await nameBms()
      const outcome = await commands.send({ type: 'start-recording', interval })
      if (!outcome.accepted) say(`The run is not recorded: ${outcome.reason}.`)
    })
  }

  async function nameBms(): Promise<void> {
    named = bms().size
    await commands.send({ type: 'name-bms', addresses: [...bms()] })
  }

  async function stop(): Promise<void> {
    await busy(async () => {
      const made = file
      const problem = store.live?.recording?.problem
      const outcome = await commands.send({ type: 'stop-recording' })
      if (!outcome.accepted) {
        say(`The recording was not ended: ${outcome.reason}.`)
        return
      }
      const text = problem ? `The recording has stopped: ${problem}.` : 'The recording is saved.'
      say(text, made === undefined ? undefined : { name: 'Play it', run: () => void play(made) })
      if (!panel.hidden) await load()
    })
  }

  async function busy(work: () => Promise<void>): Promise<void> {
    if (isBusy) return
    isBusy = true
    await work()
    isBusy = false
  }

  // The list

  const close = html(
    'button',
    { type: 'button', class: 'close', 'aria-label': 'Close' },
    icon(CLOSE),
  )
  const choice = html('select')
  for (const { seconds, name, use } of INTERVALS) {
    const option = html('option', { value: String(seconds) }, `${name}: ${use}`)
    option.selected = seconds === interval
    choice.append(option)
  }
  choice.addEventListener('change', () => {
    interval = Number(choice.value)
  })
  const rows = html('div', { class: 'items' })
  const nothing = html('p', {}, 'There are no recordings yet. Press Record to make one.')
  const folder = html('p', { class: 'folder' })
  const panel = html(
    'section',
    { id: 'recordings', 'aria-label': 'Recordings', hidden: '' },
    html('div', { class: 'title' }, html('h2', {}, 'Recordings'), close),
    html('label', {}, html('span', {}, 'Save the building, in simulated time'), choice),
    rows,
    nothing,
    folder,
  )
  let plays: HTMLButtonElement[] = []

  function createRow(info: RecordingInfo): HTMLElement {
    const button = html(
      'button',
      { type: 'button', 'aria-label': `Play ${nameOf(info.file)}` },
      icon(PLAY),
      html('span', {}, html('b', {}, nameOf(info.file)), html('small', {}, recordingInWords(info))),
    )
    button.addEventListener('click', () => void play(info.file))
    plays.push(button)
    return button
  }

  async function load(): Promise<void> {
    const outcome = await commands.send({ type: 'list-recordings' })
    const about = outcome.accepted ? outcome.about : undefined
    const found = about?.type === 'recordings' ? about.recordings : []
    plays = []
    // The one that is being made is not there to be played yet.
    const isBeingMade = (it: RecordingInfo) => it.file === file && it.length === null
    rows.replaceChildren(...found.filter((it) => !isBeingMade(it)).map(createRow))
    nothing.hidden = plays.length > 0
    setText(
      nothing,
      outcome.accepted
        ? 'There are no recordings yet. Press Record to make one.'
        : `They cannot be listed: ${outcome.reason}.`,
    )
    setText(folder, about?.type === 'recordings' ? `They are in ${about.folder}` : '')
    allowToPlay()
  }

  function allowToPlay(): void {
    for (const button of plays) {
      button.disabled = file !== undefined
      button.title = file === undefined ? '' : 'Stop the recording first'
    }
  }

  async function play(chosen: string): Promise<void> {
    if (file !== undefined) {
      say('Stop the recording first.')
      return
    }
    await busy(async () => {
      const outcome = await replay.open(chosen)
      if (!outcome.accepted) {
        say(`The recording cannot be played: ${outcome.reason}.`)
        return
      }
      show(false)
      view.placing = null
      view.screen = 'building'
    })
  }
  replay.failed = (reason) => {
    say(`The recording cannot be played on: ${reason}.`)
  }

  function show(isOpen: boolean): void {
    panel.hidden = !isOpen
    list.setAttribute('aria-expanded', String(isOpen))
    if (isOpen) void load()
  }
  list.setAttribute('aria-controls', panel.id)
  list.addEventListener('click', () => {
    show(panel.hidden === true)
    if (!panel.hidden) choice.focus()
  })
  function closeWithFocus(): void {
    show(false)
    list.focus()
  }
  close.addEventListener('click', closeWithFocus)
  addEventListener(
    'keydown',
    (event) => {
      if (event.key !== 'Escape' || panel.hidden) return
      // It only closes this, and not what is selected behind it.
      event.preventDefault()
      closeWithFocus()
    },
    { capture: true },
  )
  addEventListener('pointerdown', ({ target }) => {
    if (panel.hidden || !(target instanceof Node)) return
    if (!panel.contains(target) && !control.contains(target)) show(false)
  })

  store.subscribe(() => {
    const now = store.status === 'running' ? store.building?.recording : undefined
    control.hidden = store.status === 'replay'
    record.disabled = list.disabled = store.status !== 'running'
    choice.disabled = now !== undefined
    if (file !== now?.file) {
      file = now?.file
      allowToPlay()
    }
    const isOn = now !== undefined
    record.classList.toggle('on', isOn)
    setText(time, now ? formatDuration(now.seconds) : 'Record')
    setText(size, now ? formatSize(now.bytes) : '')
    record.title = isOn ? 'Stop recording. The time is simulated time.' : 'Record the run'
    if (isOn) record.setAttribute('aria-label', 'Stop recording')
    else record.removeAttribute('aria-label')
    if (!now) return
    if (bms().size !== named) void nameBms()
    if (now.problem && given !== now.file) {
      // It has ended by itself. What was recorded can be played.
      given = now.file
      void stop()
    }
  })

  return { control, panel }
}

/** The name without the kind of file. */
const nameOf = (file: string): string => file.replace(/\.[^.]*$/, '')

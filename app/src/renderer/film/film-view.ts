import type { Film, Shot, ShotView } from '../../shared/api'
import type { BuildingView } from '../building/building-view'
import type { View as CameraView } from '../scene/camera'
import type { Stage } from '../scene/stage'
import type { Outcome } from '../state/commands'
import type { Replay } from '../state/replay'
import type { Store } from '../state/store'
import type { Say } from '../ui/changes'
import { weatherCredit } from '../ui/details/controls'
import { html, icon, setPressed, setText } from '../ui/dom'
import type { Box } from '../ui/labels'
import type { Selection, View } from '../ui/view'
import { captionNow, type Piece, speedLabel } from './captions'
import { createEditor } from './editor'
import { canEncode, exportFilm } from './export'
import { createExportPanel, type VideoChoices } from './export-panel'
import { Overlay } from './overlay'
import { type Screen, Player } from './player'
import { LiveRun, ReplayRun, type Run } from './run'
import { shotAround, shotsIn, showIn } from './shots'
import './film.css'
import './picture.css'

/** What the film view needs of the frame around the 3D view. */
export interface FilmParts {
  /** The button that opens it. */
  readonly button: HTMLButtonElement
  readonly replay: Replay
  readonly say: Say
}

const PLAY = 'M5 3.2v9.6L12.5 8z'
const PAUSE = 'M5.5 3.5v9M10.5 3.5v9'

/** The bar hides when nothing has moved for so long, in milliseconds. */
const IDLE = 2400
/** How long the picture takes to go dark or back. As in film.css. */
const COVER = 460
/** So many times a second the values in a caption change, so that they can be read. */
const READABLE = 0.2
/** A message in the film view stays for so long, in milliseconds. */
const MESSAGE = 6000

/** What the user was looking at before. */
interface Before {
  readonly camera: CameraView
  readonly system: View['system']
  readonly selected: Selection | null
  readonly topFloor: number | null
  readonly isFrontClosed: boolean
  readonly screen: View['screen']
}

/**
 * The film view: the building alone, with shots that move the camera, captions, and a bar that hides
 * itself. When it closes, the building and the picture are as they were before. `host` is the
 * element of the 3D view, and `makeRoom` keeps the picture clear of the panels around it. `covered`
 * says where the picture has text over it, so that no name of a room is put there.
 */
export function createFilmView(
  host: HTMLElement,
  stage: Stage,
  building: BuildingView,
  store: Store,
  view: View,
  { button, replay, say }: FilmParts,
  makeRoom: () => void,
): { covered: () => readonly Box[] } {
  const cover = html('div', { class: 'cover', 'aria-hidden': 'true' })
  const [title, text] = [html('h2'), html('p')]
  const caption = html('div', { class: 'caption' }, title, text)
  const [speed, time] = [html('b'), html('span')]
  const label = html('div', { class: 'speed-label' }, speed, time)
  const credit = html('p', { class: 'credit' })
  const message = html('p', { class: 'film-message', role: 'status' })
  const barButton = (name: string, run: () => void) => {
    const made = html('button', { type: 'button' }, name)
    made.addEventListener('click', run)
    return made
  }
  const play = html('button', { type: 'button', class: 'play' })
  play.addEventListener('click', () => {
    togglePlay()
  })
  const shotButtons = html('div', { class: 'shots', role: 'group', 'aria-label': 'Shots' })
  const captions = barButton('Captions', () => {
    toggleCaptions()
  })
  const speeds = barButton('Speed', () => {
    toggleSpeed()
  })
  const edit = barButton('Edit shots', () => {
    if (isEditing) void finishEditing()
    else void startEditing()
  })
  const exportButton = barButton('Export', () => {
    void openExport()
  })
  const full = barButton('Full screen', () => {
    toggleFullScreen()
  })
  const exit = barButton('Exit', () => {
    void close()
  })
  captions.title = 'C'
  speeds.title = 'S'
  edit.title = 'E'
  exportButton.title = 'Export a video (X)'
  full.title = 'F'
  exit.title = 'Esc'
  const line = () => html('i', { 'aria-hidden': 'true' })
  const bar = html(
    'div',
    { class: 'bar', role: 'toolbar', 'aria-label': 'Film view' },
    play,
    shotButtons,
    line(),
    captions,
    speeds,
    edit,
    exportButton,
    full,
    line(),
    exit,
  )
  const editor = createEditor({
    store,
    camera: () => stage.rig.view,
    look: (to) => {
      stage.rig.fly(to, 0.6)
    },
    choose: (index) => {
      void hold(index)
    },
    show: (wanted) => {
      // What is chosen in the building brings a view of its own, but the user has one already.
      const { view: camera } = stage.rig
      showNow(wanted)
      settle()
      stage.rig.fly(camera, 0)
    },
    save: (film, index) => {
      saving = save(film, index)
    },
    preview: (index) => {
      void preview(index)
    },
    finish: () => {
      void finishEditing()
    },
  })
  const exporter = createExportPanel({
    start: (choices) => {
      void startExport(choices)
    },
    cancel: () => {
      exporting?.stop.abort(new Error('It was cancelled'))
    },
    close: () => {
      void closeExport()
    },
  })
  const picture = html('div', { class: 'film-texts' }, caption, label, credit)
  const element = html(
    'section',
    { id: 'film', 'aria-label': 'Film view', tabindex: '-1', hidden: '' },
    cover,
    picture,
    message,
    bar,
    editor.element,
    exporter.element,
  )
  host.after(element)

  let player: Player | undefined
  let run: Run | undefined
  let before: Before | undefined
  let isLive = true
  let hasCaptions = true
  let hasSpeed = true
  let isEditing = false
  /** Whether the export panel is there, or about to come. Nobody can reach what is behind it. */
  let isExportOpen = false
  let isPreview = false
  /** What was chosen for the export that is about to begin. Nothing when the panel was closed. */
  let wanted: VideoChoices | undefined
  /** The export that runs. `done` never fails, and comes when all is as before. */
  let exporting: { readonly stop: AbortController; readonly done: Promise<void> } | undefined
  /** Whether it is about to open or to close. Nobody can do anything in the meantime. */
  let isBusy = false
  let sinceText = 0
  let idle: ReturnType<typeof setTimeout> | undefined
  let messageTimer: ReturnType<typeof setTimeout> | undefined
  let isSettling = false
  /** Where the caption and the label of the speed are. */
  let covered: readonly Box[] = []
  /** The shots that the building has taken last from the editor. */
  let taken: readonly Shot[] = []
  /** The change that was sent last. */
  let saving = Promise.resolve()

  /** Whether the user moves the camera, and the shot waits. */
  const isFree = () => isEditing && !isPreview

  /** The shots of the building, or one round it when it has none. */
  const orAround = (shots: readonly Shot[]): readonly Shot[] =>
    shots.length > 0 ? shots : [shotAround(building.around(5))]

  const showNow = (wanted: ShotView | undefined) => {
    if (store.building) showIn(view, wanted, store.building)
  }

  const screen: Screen = {
    cover: async (isCovered) => {
      cover.classList.toggle('on', isCovered)
      if (isCovered) await wait(COVER)
      // The picture is smoothed over time, and has to forget the last shot first.
      else await wait(0)
    },
    show: (wanted, atOnce) => {
      showNow(wanted)
      if (atOnce) settle()
    },
    look: (to) => {
      stage.rig.film(to)
      const [[x, y, z], [toX, toY, toZ]] = [to.position, to.target]
      const distance = Math.hypot(x - toX, y - toY, z - toZ)
      stage.focus = { distance, blur: blurAt(distance) }
    },
    changed: () => {
      showBar()
      writeCaption()
    },
    failed: (reason) => {
      tell(`This part of the shot was left out: ${reason}.`)
    },
  }

  function settle(): void {
    isSettling = true
    stage.settle()
    isSettling = false
    // The caption is written with the cut, and changes in the same frames each time after it.
    sinceText = 0
  }

  function tell(said: string): void {
    setText(message, said)
    clearTimeout(messageTimer)
    messageTimer = setTimeout(() => {
      setText(message, '')
    }, MESSAGE)
  }

  function showBar(): void {
    if (!player) return
    const { index, isPlaying, shots } = player
    const name = isPlaying ? 'Pause' : 'Play'
    if (play.getAttribute('aria-label') !== name) {
      play.setAttribute('aria-label', name)
      play.title = `${name} (Space)`
      play.replaceChildren(icon(isPlaying ? PAUSE : PLAY))
    }
    const names = shots.map((shot) => shot.name)
    const known = [...shotButtons.children].map((it) => it.textContent)
    if (names.join('\n') !== known.join('\n')) {
      shotButtons.replaceChildren(
        ...names.map((shot, at) =>
          barButton(shot, () => {
            if (isEditing) editor.choose(at)
            else void player?.begin(at)
          }),
        ),
      )
    }
    ;[...shotButtons.children].forEach((it, at) => {
      setPressed(it as HTMLButtonElement, at === index)
      if (at === index) it.scrollIntoView({ block: 'nearest', inline: 'nearest' })
    })
    setPressed(captions, hasCaptions)
    setPressed(speeds, hasSpeed)
    setPressed(edit, isEditing)
    const { canChange } = shotsIn(store)
    edit.disabled = !canChange
    edit.title = canChange ? 'E' : 'These shots belong to another building than the one that runs'
    element.dataset['shot'] = String(index + 1)
    element.dataset['state'] = isEditing ? 'editing' : isPlaying ? 'playing' : 'paused'
    element.classList.toggle('editing', isFree())
    document.body.classList.toggle('film-is-edited', isFree())
  }

  function writeCaption(): void {
    const { building: now } = store
    // While the picture goes dark, it is still that of the shot before.
    const shot = player?.shown
    if (!now || !shot) {
      // Nothing of the last time that the film view was open, or of a shot that was deleted.
      caption.hidden = label.hidden = true
      covered = []
      return
    }
    write(title, captionNow(shot.caption?.title ?? '', now))
    write(text, captionNow(shot.caption?.text ?? '', now))
    caption.hidden = !hasCaptions || (title.textContent === '' && text.textContent === '')
    const fast = hasSpeed ? speedLabel(now, shot.speed) : null
    label.hidden = !fast
    if (fast) {
      setText(speed, fast.speed)
      setText(time, fast.time)
    }
    setText(credit, weatherCredit(now))
    covered = [caption, label].filter((it) => !it.hidden).map((it) => it.getBoundingClientRect())
  }

  async function open(): Promise<void> {
    if (isBusy || run || !store.building) return
    isBusy = true
    isLive = store.status === 'running'
    const entered = isLive ? new LiveRun(store) : new ReplayRun(store, replay)
    before = {
      camera: stage.rig.view,
      system: view.system,
      selected: view.selected,
      topFloor: view.topFloor,
      isFrontClosed: view.isFrontClosed,
      screen: view.screen,
    }
    // First, because the time bar would else take the pause for one of the user.
    view.isFilming = true
    const outcome = await entered.enter()
    isBusy = false
    if (!outcome.accepted) {
      view.isFilming = false
      say(`The film view was not opened: ${outcome.reason}.`)
      return
    }
    run = entered
    view.placing = null
    player = new Player(orAround(shotsIn(store).film.shots), run, screen)
    element.hidden = false
    document.body.classList.add('filming')
    makeRoom()
    setText(message, '')
    element.focus({ preventScroll: true })
    wake()
    void player.begin(0)
  }

  /** `isGone` says that the building itself has ended, so that nothing can be put back in it. */
  async function close(isGone = false): Promise<void> {
    if (isBusy || !run || !before) return
    isBusy = true
    exporting?.stop.abort(new Error('The recording is gone'))
    await exporting?.done
    exporter.close()
    setExportOpen(false)
    editor.commit()
    player?.stop()
    const back: Outcome = isGone ? { accepted: true } : await run.leave()
    player = undefined
    run = undefined
    isEditing = isPreview = false
    covered = []
    editor.close()
    clearTimeout(idle)
    clearTimeout(messageTimer)
    if (document.fullscreenElement) void document.exitFullscreen()
    element.hidden = true
    cover.classList.remove('on')
    document.body.classList.remove('filming', 'film-is-edited', 'shows-bar')
    stage.focus = null
    stage.rig.film(null)
    view.system = before.system
    view.topFloor = before.topFloor
    view.isFrontClosed = before.isFrontClosed
    view.selected = before.selected
    view.screen = before.screen
    settle()
    makeRoom()
    stage.rig.fly(before.camera, 0)
    before = undefined
    view.isFilming = false
    isBusy = false
    button.focus({ preventScroll: true })
    if (!back.accepted) say(`The building could not be put back: ${back.reason}.`)
  }

  function togglePlay(): void {
    if (isPreview) {
      void stopPreview()
      return
    }
    if (isEditing) {
      editor.preview()
      return
    }
    if (player) void player.setPlaying(!player.isPlaying)
  }

  function toggleCaptions(): void {
    hasCaptions = !hasCaptions
    screen.changed()
  }

  function toggleSpeed(): void {
    hasSpeed = !hasSpeed
    screen.changed()
  }

  function toggleFullScreen(): void {
    if (document.fullscreenElement) {
      void document.exitFullscreen()
      return
    }
    document.documentElement.requestFullscreen().catch(() => {
      tell('Full screen does not work here.')
    })
  }

  // The export.

  function setExportOpen(isOpen: boolean): void {
    isExportOpen = isOpen
    wanted = undefined
    // Also not with the keyboard.
    bar.inert = host.inert = editor.element.inert = isOpen
  }

  async function openExport(): Promise<void> {
    if (!player || !run || isBusy || isExportOpen) return
    const [filmed, behind] = [player, run]
    // Before the editor closes, which takes a moment, so that nobody opens it again meanwhile.
    setExportOpen(true)
    await finishEditing()
    await filmed.setPlaying(false)
    // The recording may have ended, and the film view with it.
    if (!isShown(filmed)) return
    const recorded = behind instanceof ReplayRun ? behind.left : null
    exporter.open({ shots: filmed.shots, recorded, hasCaptions, hasSpeed })
  }

  const isShown = (filmed: Player) => player === filmed && !isBusy

  /** The film goes on from the beginning of its shot. */
  async function closeExport(): Promise<void> {
    if (exporting || exporter.element.hidden) return
    exporter.close()
    setExportOpen(false)
    element.focus({ preventScroll: true })
    wake()
    if (player) await player.begin(player.index)
  }

  /** What can be exported now, if this is still what the user wants. */
  const exportable = (choices: VideoChoices) =>
    choices === wanted && player && run instanceof ReplayRun && !exporting && !isBusy
      ? { player, run }
      : null

  async function startExport(choices: VideoChoices): Promise<void> {
    wanted = choices
    const { format } = choices
    const hasEncoder = await canEncode(format).catch(() => false)
    // The user may have changed their mind, and the recording may have ended.
    if (!exportable(choices)) return
    if (!hasEncoder) {
      const other = format.size.width > 1920 ? ' Choose Full HD.' : ''
      exporter.end(`This computer has no encoder for a video of this size.${other}`, true)
      return
    }
    const name = store.building?.model.name ?? 'Building'
    let video
    try {
      video = await window.buildingSimulator.createVideo(name)
    } catch (error) {
      if (!exportable(choices)) return
      exporter.end(`The video could not be begun: ${reasonOf(error)}.`, true)
      return
    }
    // The question where to save it may have been open for long.
    const filmed = exportable(choices)
    if (!video || !filmed) {
      await video?.discard()
      return
    }

    const usual = { player: filmed.player, hasCaptions, hasSpeed }
    const stop = new AbortController()
    const shots = choices.shots.flatMap((at) => usual.player.shots[at] ?? [])
    usual.player.stop()
    player = new Player(shots, filmed.run, { ...screen, cover: () => Promise.resolve() })
    ;({ hasCaptions, hasSpeed } = choices)
    exporter.begin(video.name)
    document.body.classList.add('is-exporting')
    const film = exportFilm({
      stage,
      replay,
      player,
      overlay: new Overlay(document.querySelector('#room-labels'), picture),
      format,
      isDraft: window.buildingSimulator.draftVideos,
      video,
      canvas: exporter.canvas,
      signal: stop.signal,
      onProgress: (done, total) => {
        exporter.progress(done, total)
      },
    })
    const { name: file } = video
    const done = film
      .then(
        (saved) => {
          const why = `${file} could not be replaced. It may be open in another program.`
          exporter.end(`The video is saved as ${saved}.${saved === file ? '' : ` ${why}`}`)
        },
        (error: unknown) => {
          // Something may also have gone wrong while it was cancelled.
          const isCancelled = error === stop.signal.reason
          if (isCancelled) exporter.end('The export was cancelled. Nothing is left of it.')
          else exporter.end(`The video was not saved: ${reasonOf(error)}.`, true)
        },
      )
      .then(async () => {
        document.body.classList.remove('is-exporting')
        player?.stop()
        ;({ player, hasCaptions, hasSpeed } = usual)
        exporting = undefined
        // When the film view is about to close, the building is put back there.
        if (!isBusy) await player.begin(player.index, { still: true })
      })
    exporting = { stop, done }
    await done
  }

  // The editor.

  async function startEditing(): Promise<void> {
    if (!player || isBusy || !shotsIn(store).canChange) return
    isEditing = true
    const { index } = player
    taken = player.shots
    editor.open({ shots: [...player.shots] }, index)
    await hold(index)
  }

  /** Shows the beginning of a shot, and gives the camera to the user. */
  async function hold(index: number): Promise<void> {
    if (!player) return
    isPreview = false
    await player.begin(index, { still: true })
    if (!isFree()) return
    stage.rig.film(null)
    // The user moves the camera now, and must see everything.
    stage.focus = null
  }

  async function save(film: Film, index: number): Promise<void> {
    player?.setShots(film.shots, index)
    const outcome = await store.commands.send({ type: 'set-film', film })
    if (outcome.accepted) taken = film.shots
    editor.saved(outcome)
  }

  async function preview(index: number): Promise<void> {
    if (!player) return
    isPreview = true
    await player.begin(index, { ended: () => void stopPreview() })
  }

  async function stopPreview(): Promise<void> {
    if (!player) return
    const { index } = player
    await hold(index)
    editor.focus()
  }

  async function finishEditing(): Promise<void> {
    if (!isEditing) return
    // It also takes in what is still being typed.
    editor.close()
    isEditing = isPreview = false
    await saving
    // The film view may have been closed in the meantime.
    if (!player) return
    const { index } = player
    // Without a change that the building did not take.
    player.setShots(orAround(taken))
    element.focus({ preventScroll: true })
    await player.begin(index)
  }

  // Before the button itself acts.
  element.addEventListener(
    'click',
    ({ target }) => {
      if (isEditing && target instanceof Element && target.closest('button')) editor.commit()
    },
    true,
  )

  // The bar.

  function wake(): void {
    if (!run) return
    document.body.classList.add('shows-bar')
    clearTimeout(idle)
    idle = setTimeout(sleep, IDLE)
  }

  function sleep(): void {
    // Whoever is about to press a button still needs it, and so does whoever edits.
    if (isEditing || bar.matches(':hover, :focus-within')) idle = setTimeout(sleep, IDLE)
    else document.body.classList.remove('shows-bar')
  }

  for (const moves of ['pointermove', 'pointerdown', 'focusin'] as const) {
    addEventListener(moves, wake)
  }

  const KEYS: Readonly<Record<string, () => void>> = {
    ' ': togglePlay,
    c: toggleCaptions,
    s: toggleSpeed,
    f: toggleFullScreen,
    x: () => void openExport(),
    e: () => {
      edit.click()
    },
    ArrowRight: () => {
      if (player && !isEditing) void player.begin(player.index + 1)
    },
    ArrowLeft: () => {
      if (player && !isEditing) void player.begin(player.index - 1)
    },
  }

  // Before all others, because no key may do anything in what is hidden behind the film view.
  addEventListener(
    'keydown',
    (event) => {
      if (!view.isFilming) return
      // A question, for example of the File menu, has the keys for itself.
      if (document.querySelector('dialog[open]')) return
      // The camera has these keys while the user moves it.
      const isAtPicture = event.target instanceof Element && event.target.closest('canvas') !== null
      if (isFree() && isAtPicture && event.key.startsWith('Arrow')) return
      event.stopImmediatePropagation()
      // The File menu may be about to save.
      if (event.ctrlKey || event.metaKey) editor.commit()
      if (!player || event.ctrlKey || event.metaKey || event.altKey) return
      const { key, target } = event
      if (isExportOpen) {
        // While a video is made, only its button stops it, and not a key that was pressed in passing.
        if (key === 'Escape') void closeExport()
        return
      }
      if (key === 'Escape') {
        event.preventDefault()
        if (isPreview) void stopPreview()
        else if (isEditing) void finishEditing()
        else void close()
        return
      }
      const isIn = (what: string) => target instanceof Element && target.closest(what) !== null
      if (isIn('input, select, textarea')) return
      if (key === ' ' && isIn('button')) return
      const number = Number(key)
      const act =
        !isEditing && Number.isInteger(number) && number >= 1 && number <= player.shots.length
          ? () => void player?.begin(number - 1)
          : KEYS[key.length === 1 ? key.toLowerCase() : key]
      if (!act) return
      event.preventDefault()
      wake()
      if (!event.repeat) act()
    },
    true,
  )

  // The page.

  button.addEventListener('click', () => {
    void open()
  })
  const showState = () => {
    const { status } = store
    button.disabled = (status !== 'running' && status !== 'replay') || !store.building
    if (!run || isBusy) return
    const isSame = status === (isLive ? 'running' : 'replay')
    if (!isSame) void close(true)
  }
  store.subscribe(showState)
  showState()

  stage.onFrame((seconds) => {
    if (!player || isSettling) return
    // The export lets the time pass itself, before it draws a frame.
    if (!exporting) player.tick(seconds)
    sinceText += seconds
    if (sinceText < READABLE) return
    sinceText = 0
    writeCaption()
  })
  return { covered: () => covered }
}

const wait = (milliseconds: number) =>
  new Promise<void>((resolve) => {
    setTimeout(resolve, milliseconds)
  })

const reasonOf = (error: unknown): string =>
  (error instanceof Error ? error.message : String(error)).replace(/\.$/, '')

/** Close to something small, a lens blurs more of what is around it than far away. */
const blurAt = (distance: number): number => Math.min(0.8, Math.max(0.3, 0.95 - distance * 0.014))

/** The values change many times a second, so the page is only touched when the text does. */
function write(element: HTMLElement, pieces: readonly Piece[]): void {
  const parts = pieces.map(({ text, isBold }) => ({ text, name: isBold ? 'B' : 'SPAN' }))
  const known = [...element.children]
  if (
    known.length === parts.length &&
    parts.every(({ name }, index) => known[index]?.nodeName === name)
  ) {
    parts.forEach(({ text }, index) => {
      const piece = known[index]
      if (piece) setText(piece, text)
    })
    return
  }
  element.replaceChildren(
    ...parts.map(({ text, name }) => html(name === 'B' ? 'b' : 'span', {}, text)),
  )
}

import type { ShotAction, Tour, TourStop } from '../../shared/api'
import type { BuildingView } from '../building/building-view'
import { LiveRun } from '../film/run'
import { cameraViewOf, showIn } from '../film/shots'
import type { Stage } from '../scene/stage'
import type { Outcome } from '../state/commands'
import type { Store } from '../state/store'
import type { Say } from './changes'
import { html, icon } from './dom'
import { keepTime, TourPlayer } from './tour'
import { createTourList, PLAY } from './tour-list'
import type { View } from './view'

const CLOSE = 'm4 4 8 8M12 4l-8 8'

/** How often the values in a text change, in milliseconds, so that they can be read. */
const READABLE = 200

/** The buttons that start the tours of a building. They are hidden when it has none. */
export interface TourButtons {
  readonly building: HTMLButtonElement
  readonly bms: HTMLButtonElement
}

export function createTourButtons(): TourButtons {
  const create = () =>
    html(
      'button',
      { type: 'button', class: 'tour-start', hidden: '' },
      icon(PLAY),
      html('span', {}, 'Play the tour'),
    )
  return { building: create(), bms: create() }
}

/** What a tour of the building needs of the frame around the 3D view. */
export interface TourParts {
  readonly tours: TourButtons
  readonly say: Say
}

/** One that runs, with what it has to put back. */
interface Running {
  readonly tour: Tour
  readonly player: TourPlayer
  readonly run: LiveRun
  readonly update: () => void
  /** Puts back what the user was looking at. */
  readonly lookBack: () => void
  readonly stopTime: () => void
  readonly button: HTMLButtonElement
}

/**
 * The tours of the whole building, in the place of the panel on the right. A stop can change the
 * building, for example shut the heating. So the building is kept as it was when the tour began, as
 * in the film view. It goes back to that before each stop, and when the tour ends. `host` is the
 * element of the 3D view.
 */
export function createBuildingTours(
  host: HTMLElement,
  stage: Stage,
  building: BuildingView,
  store: Store,
  view: View,
  { tours, say }: TourParts,
): void {
  const name = html('h2')
  const close = html(
    'button',
    { type: 'button', class: 'close', 'aria-label': 'End the tour' },
    icon(CLOSE),
  )
  close.title = 'End the tour (Esc)'
  close.addEventListener('click', () => {
    running?.player.end()
  })
  const note = html(
    'p',
    { class: 'note' },
    'Whatever happens here, the building is as it was before when the tour ends.',
  )
  const place = html('div')
  const element = html(
    'aside',
    { id: 'tour', 'aria-label': 'Guided tour', tabindex: '-1', hidden: '' },
    html('div', { class: 'head' }, name, close),
    html('div', { class: 'body' }, place, note),
  )
  host.after(element)

  let running: Running | undefined
  /** Whether one is about to begin or to end. Nobody can do anything in the meantime. */
  let isBusy = false
  /** Another one for each stop, so that a slow one cannot come after the next. */
  let arrivals = 0
  /** Whether the building is as the stop wants it, so that its events can happen. */
  let isThere = false
  /** How many events of the stop have happened. */
  let done = 0

  const tell = (outcome: Outcome) => {
    if (!outcome.accepted) say(`This part of the tour was left out: ${outcome.reason}.`)
  }

  async function start(tour: Tour, button: HTMLButtonElement): Promise<void> {
    if (isBusy || running || !store.building) return
    isBusy = true
    const camera = stage.rig.view
    const putBack = view.remember()
    const run = new LiveRun(store)
    // First, because the time bar would else take the pause for one of the user.
    view.isTouring = true
    const entered = await run.enter()
    isBusy = false
    if (!entered.accepted) {
      view.isTouring = false
      say(`The tour was not started: ${entered.reason}.`)
      return
    }
    const player = new TourPlayer(tour.stops, {
      arrive: (index) => void arrive(index),
      changed: () => void followPlayer(),
      ended: () => void leave(),
    })
    const list = createTourList(player)
    const update = () => {
      if (store.building) list.update(store.building)
      element.dataset['state'] = player.isPlaying ? 'playing' : 'paused'
      element.dataset['stop'] = String((player.index ?? 0) + 1)
    }
    let sinceText = 0
    running = {
      tour,
      player,
      run,
      update,
      lookBack: () => {
        putBack()
        // After what was selected has moved it.
        stage.rig.fly(camera)
      },
      stopTime: keepTime((seconds) => {
        // While the building goes back, nobody sees the stop yet.
        if (isThere) player.tick(seconds)
        makeEventsHappen()
        sinceText += seconds * 1000
        if (sinceText < READABLE) return
        sinceText = 0
        running?.update()
      }),
      button,
    }
    name.textContent = tour.name
    place.replaceChildren(list.element)
    element.hidden = false
    setOthersOff(true)
    element.focus({ preventScroll: true })
    player.play()
  }

  async function arrive(index: number): Promise<void> {
    const stop = running?.tour.stops[index]
    if (!running || !stop) return
    const { run, player } = running
    const arrival = ++arrivals
    const isOld = () => arrival !== arrivals
    isThere = false
    done = 0
    running.update()
    const back = await run.back()
    if (isOld()) return
    tell(back)
    look(stop)
    if (player.isPlaying) await letTimeGo(stop)
    if (isOld()) return
    isThere = true
  }

  function look({ view: wanted, camera }: TourStop): void {
    if (store.building) showIn(view, wanted, store.building)
    if (camera) stage.rig.fly(cameraViewOf({ ...camera, duration_s: 0 }))
    // What is selected has the camera already.
    else if (!view.selected) building.lookAtAll()
  }

  /** Lets the time of the building go as the stop wants it, or stops it while the tour waits. */
  async function letTimeGo({ speed = 1 }: TourStop): Promise<void> {
    if (!running) return
    const { run, player } = running
    const arrival = arrivals
    let isGoing: boolean
    do {
      isGoing = player.isPlaying
      tell(await run.go(isGoing ? speed : 0))
      // The user may have changed their mind in the meantime. At another stop, or when the tour has
      // ended, somebody else decides.
    } while (arrival === arrivals && isGoing !== player.isPlaying)
  }

  async function followPlayer(): Promise<void> {
    if (!running) return
    const { tour, player, update } = running
    update()
    const stop = tour.stops[player.index ?? -1]
    // Whoever arrives at a stop asks for its speed.
    if (stop && isThere) await letTimeGo(stop)
  }

  function makeEventsHappen(): void {
    if (!running || !isThere) return
    const { tour, player } = running
    const { events = [] } = tour.stops[player.index ?? -1] ?? {}
    const due = events
      .toSorted((a, b) => a.at_s - b.at_s)
      .filter(({ at_s: at }) => at <= player.seconds)
    for (const { action } of due.slice(done)) act(action)
    done = due.length
  }

  function act(action: ShotAction): void {
    if (action.type === 'show') {
      if (store.building) showIn(view, action.view, store.building)
      return
    }
    void running?.run.act(action).then(tell)
  }

  /** `isGone` says that the building itself has ended, so that nothing can be put back in it. */
  async function leave(isGone = false): Promise<void> {
    if (isBusy || !running) return
    isBusy = true
    const { run, lookBack, stopTime, button } = running
    running = undefined
    arrivals += 1
    isThere = false
    stopTime()
    const back: Outcome = isGone ? { accepted: true } : await run.leave()
    element.hidden = true
    setOthersOff(false)
    lookBack()
    view.isTouring = false
    isBusy = false
    button.focus({ preventScroll: true })
    if (!back.accepted) say(`The building could not be put back: ${back.reason}.`)
    else if (!isGone) say('The tour is over. The building is as it was before.')
  }

  /** Nobody can change the building during a tour, because all of it is put back. */
  function setOthersOff(areOff: boolean): void {
    document.body.classList.toggle('touring', areOff)
    for (const it of document.querySelectorAll<HTMLElement>(
      '#top, #left, #right, #bms, #bottom, #recordings',
    )) {
      it.inert = areOff
    }
  }

  // Before all others, because no key may do anything in what waits behind the tour.
  addEventListener(
    'keydown',
    (event) => {
      if (!view.isTouring || document.querySelector('dialog[open]')) return
      const { key, target } = event
      const isIn = (what: string) => target instanceof Element && target.closest(what) !== null
      // The camera has these keys while the picture has the focus.
      if (isIn('canvas') && key.startsWith('Arrow')) return
      event.stopImmediatePropagation()
      if (!running || event.ctrlKey || event.metaKey || event.altKey) return
      if (key === ' ' && isIn('button')) return
      const { player } = running
      const act = {
        Escape: () => {
          player.end()
        },
        ' ': () => {
          if (player.isPlaying) player.pause()
          else player.play()
        },
        ArrowRight: () => {
          player.next()
        },
        ArrowLeft: () => {
          player.back()
        },
      }[key]
      if (!act) return
      event.preventDefault()
      if (!event.repeat) act()
    },
    true,
  )

  for (const which of ['building', 'bms'] as const) {
    const button = tours[which]
    button.addEventListener('click', () => {
      const tour = store.building?.model.tours?.[which]
      if (tour) void start(tour, button)
    })
  }
  const showState = () => {
    const isRunning = store.status === 'running'
    for (const which of ['building', 'bms'] as const) {
      // A recording cannot be changed, so a tour of it would show nothing.
      tours[which].hidden = !isRunning || !store.building?.model.tours?.[which]
    }
    if (running && !isRunning) void leave(true)
  }
  store.subscribe(showState)
  showState()
}

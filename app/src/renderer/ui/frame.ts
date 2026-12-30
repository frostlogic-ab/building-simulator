import type { FilmParts } from '../film/film-view'
import { createTourButtons, type TourParts } from './building-tour'
import { createFilmButton } from '../film/film-button'
import type { BuildingsApi, BuildingSummary } from '../../shared/start-api'
import type { Place } from '../placing/place'
import { Replay } from '../state/replay'
import type { Store } from '../state/store'
import { createAddEquipment, type Examples } from './add-equipment'
import type { BmsFeed } from './bms/feed'
import { BmsList, type BmsProject } from './bms-list'
import { createBmsScreen } from './bms-screen'
import { Changes, type Say } from './changes'
import { createDetails } from './details/panel'
import { createDifferences } from './differences'
import { html } from './dom'
import { createEquipmentProblems } from './equipment-problems'
import { createNetworkAccess } from './network-access'
import { createPermission } from './permission'
import { Placement } from './placement'
import { createProblem } from './problem'
import { createProgramsList } from './programs-list'
import { createRecordings } from './recordings'
import { createReplayBar } from './replay-bar'
import { createChooser } from './start/chooser'
import { createSaveAsTemplate } from './start/save-as-template'
import { createSystemsList } from './systems-list'
import { createTimeBar } from './time-bar'
import { createAddButton, createTopBar } from './top-bar'
import type { Placing, View } from './view'
import { tellTrips } from './trips'

/** How long a message stays, in milliseconds. One with a button stays longer. */
const MESSAGE_TIME = 6000
const ACTION_TIME = 12_000

/**
 * The frame around the 3D view: a bar at the top, the systems on the left, details on the right and
 * time at the bottom. The 3D view belongs in `stage`, which fills the window behind them. Its padding
 * is the room that they take. What it has to set goes in `side`, below the systems. `runBms` starts
 * or stops the BMS, and `bmsProject` has its devices. `examples` are of equipment with a program.
 * `place` puts equipment where the user has chosen. `buildings` opens other ones than this one, which is
 * `opened`.
 */
export function createFrame(
  store: Store,
  view: View,
  restart: () => void,
  allowProgram: (equipment: string, fingerprint: string) => void,
  feed: BmsFeed,
  runBms: (on: boolean) => Promise<void>,
  bmsProject: BmsProject,
  examples: Examples,
  buildings: BuildingsApi,
  opened: BuildingSummary,
): {
  elements: HTMLElement[]
  stage: HTMLElement
  side: HTMLElement
  place: (placing: Placing, place: Place) => void
  /** What the film view and the tours of the building need of the frame. */
  film: FilmParts & TourParts
} {
  const stage = html('main', { id: 'view' })
  const side = html('div', { id: 'left' })
  const message = html('div', { class: 'message', role: 'status' })
  let timer: ReturnType<typeof setTimeout> | undefined
  const say: Say = (text, action) => {
    message.replaceChildren(html('span', {}, text))
    if (action) {
      const button = html('button', { type: 'button', class: 'main-action' }, action.name)
      button.addEventListener('click', () => {
        message.replaceChildren()
        action.run()
      })
      message.append(button)
    }
    clearTimeout(timer)
    timer = setTimeout(fade, action ? ACTION_TIME : MESSAGE_TIME)
  }
  function fade(): void {
    // Whoever is about to press the button still needs it.
    if (message.matches(':hover, :focus-within')) timer = setTimeout(fade, 1000)
    else message.replaceChildren()
  }
  const changes = new Changes(store, view, say)
  tellTrips(store, view, say)
  const bms = new BmsList(bmsProject, async () => {
    // One that the user has stopped reads its project when it starts.
    if (feed.status !== 'running' && feed.status !== 'starting') return
    await runBms(false)
    await runBms(true)
  })
  let isBmsRunning = false
  feed.subscribe(() => {
    // The folder of the project is there at the latest when a BMS runs.
    const wasRunning = isBmsRunning
    isBmsRunning = feed.status === 'running'
    if (isBmsRunning && !wasRunning) void bms.load()
  })
  let wasBorrowed = false
  const placement = new Placement(store, view, changes, bms, say)
  view.subscribe(() => {
    // What to do now is said in the same place.
    if (view.placing) message.replaceChildren()
    // What was said is about what the film view and a tour hide.
    if (view.isBorrowed && !wasBorrowed) message.replaceChildren()
    wasBorrowed = view.isBorrowed
  })

  // A click with the mouse does not move the focus to the button. The space bar then still pauses,
  // also right after a click on a speed.
  addEventListener('mousedown', (event) => {
    if (event.target instanceof Element && event.target.closest('button')) event.preventDefault()
  })

  const systems = createSystemsList(store, view)
  systems.append(createProgramsList(store, view, say))
  side.append(systems)

  const addButton = createAddButton()
  const library = createAddEquipment(store, view, addButton, examples)
  addButton.addEventListener('click', library.toggle)
  const filmButton = createFilmButton()
  const tours = createTourButtons()

  const chooseButton = html('button', { type: 'button' })

  const replay = new Replay(store)
  let wasReplay = false
  store.subscribe(() => {
    // What was said was about the other building.
    const isReplay = store.status === 'replay'
    if (isReplay !== wasReplay) message.replaceChildren()
    wasReplay = isReplay
  })
  const recordings = createRecordings(store, view, replay, () => feed.addresses, say)
  const access = createNetworkAccess(store, say)
  const { banner, timeline } = createReplayBar(store, replay)

  const elements = [
    createTopBar(
      store,
      view,
      feed,
      () => {
        void changes.undo()
      },
      addButton,
      filmButton,
      chooseButton,
      opened,
    ),
    createChooser(buildings, chooseButton),
    library.element,
    side,
    stage,
    createDetails(store, view, changes, placement, access, say, tours.building),
    createBmsScreen(view, feed, runBms, bms, say, tours.bms),
    recordings.panel,
    banner,
    createTimeBar(store, view, replay, recordings.control, timeline, (reason) => {
      say(`The speed was not changed: ${reason}.`)
    }),
    createDifferences(store),
    createEquipmentProblems(store),
    createProblem(store, restart),
    createPermission(store, allowProgram),
    access.dialog,
    createSaveAsTemplate(buildings, store, opened.name, say),
    message,
  ]
  return {
    elements,
    stage,
    side,
    place: (placing, place) => void placement.place(placing, place),
    film: { button: filmButton, replay, say, tours },
  }
}

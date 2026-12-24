import type { BuildingSummary } from '../shared/start-api'
import { showStage } from './stage-view'
import { connect } from './state/connection'
import { Store } from './state/store'
import { connectBms } from './ui/bms/connection'
import { BmsFeed } from './ui/bms/feed'
import { createFrame } from './ui/frame'
import { createOpening, type Opening } from './ui/start/opening'
import { createStartPage } from './ui/start/start-page'
import { View } from './ui/view'
import './style.css'

/**
 * How long the picture with the name of a building stays at most when the building runs already, in
 * milliseconds. The 3D view can take longer on a computer without a graphics card.
 */
const LONGEST_COVER = 3000

const root = document.querySelector('#app')
if (!root) throw new Error('index.html has no #app element')

/** Shows the building that is open. It is covered by `opening` until it can be seen. */
function showBuilding(root: Element, { place: standsIn }: BuildingSummary, opening: Opening): void {
  const {
    startCore,
    restartCore,
    startBms,
    stopBms,
    onBmsMoved,
    allowProgram,
    bmsDevices,
    addToBms,
    removeFromBms,
    examples,
    copyExample,
  } = window.buildingSimulator

  const store = new Store()
  const feed = new BmsFeed()
  feed.subscribe(() => {
    store.knowBms(feed.addresses)
  })
  const view = new View()
  const { elements, stage, side, place } = createFrame(
    store,
    view,
    () => {
      void connect(store, restartCore)
      void connectBms(feed, startBms)
    },
    allowProgram,
    feed,
    (on) => (on ? connectBms(feed, startBms) : stopBms()),
    { devices: bmsDevices, add: addToBms, remove: removeFromBms },
    { all: examples, copy: copyExample },
    window.buildingSimulator,
    standsIn,
  )
  root.replaceChildren(...elements, opening.element)

  const hasStarted = new Promise<void>((resolve) => {
    const stop = store.subscribe(() => {
      if (store.status === 'starting') return
      stop()
      resolve()
    })
  })
  void connect(store, startCore)
  void connectBms(feed, startBms)

  onBmsMoved(() => {
    void connectBms(feed, startBms)
  })

  const isDrawn = showStage(stage, store, view, side, place)
  void hasStarted.then(async () => {
    const longest = new Promise((resolve) => setTimeout(resolve, LONGEST_COVER))
    // What went wrong must be seen at once.
    if (store.status === 'running') await Promise.race([isDrawn, longest])
    opening.done()
  })
}

const opening = createOpening()
window.buildingSimulator.onChange(opening.show)
void window.buildingSimulator.openBuilding().then((building) => {
  if (building) {
    opening.show({ kind: 'opening', name: building.name })
    showBuilding(root, building, opening)
  } else {
    root.replaceChildren(...createStartPage(window.buildingSimulator), opening.element)
  }
})

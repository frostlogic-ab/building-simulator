import { showStage } from './stage-view'
import { connect } from './state/connection'
import { Store } from './state/store'
import { connectBms } from './ui/bms/connection'
import { BmsFeed } from './ui/bms/feed'
import { createFrame } from './ui/frame'
import { View } from './ui/view'
import './style.css'

const root = document.querySelector('#app')
if (!root) throw new Error('index.html has no #app element')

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
const { elements, stage, side, place, film } = createFrame(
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
)
root.replaceChildren(...elements)

void connect(store, startCore)
void connectBms(feed, startBms)

onBmsMoved(() => {
  void connectBms(feed, startBms)
})

void showStage(stage, store, view, side, place, film)

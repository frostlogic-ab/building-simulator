import { connect } from './state/connection'
import { Store } from './state/store'
import { createFrame } from './ui/frame'
import { View } from './ui/view'
import './style.css'

const root = document.querySelector('#app')
if (!root) throw new Error('index.html has no #app element')

const store = new Store()
const view = new View()

root.replaceChildren(
  ...createFrame(store, view, () => {
    void connect(store, window.buildingSimulator.restartCore)
  }),
)

void connect(store, window.buildingSimulator.startCore)

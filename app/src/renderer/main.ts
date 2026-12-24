import { connect } from './state/connection'
import { Store, type Status } from './state/store'
import { showStage } from './stage-view'
import './style.css'

const PROBLEMS: Partial<Record<Status, string>> = {
  stopped: 'The building has stopped unexpectedly.',
  failed: 'The building could not start.',
}

const root = document.querySelector('#app')
if (!root) throw new Error('index.html has no #app element')

const heading = document.createElement('h1')
heading.textContent = 'Building Simulator'
const name = document.createElement('p')
const time = document.createElement('time')

const problem = document.createElement('div')
problem.setAttribute('role', 'alert')
const explanation = document.createElement('p')
const restart = document.createElement('button')
restart.textContent = 'Start again'
const note = document.createElement('p')
note.textContent = 'The building then begins from its start.'

root.replaceChildren(heading, name, time, problem)

const store = new Store()

store.subscribe(() => {
  const { building, status } = store
  name.textContent = building?.model.name ?? ''
  time.textContent = building?.time.slice(0, 19).replace('T', ' ') ?? ''
  const text = PROBLEMS[status]
  if (!text) {
    problem.replaceChildren()
  } else if (!problem.hasChildNodes()) {
    explanation.textContent = text
    problem.replaceChildren(explanation, restart, note)
  }
})

restart.addEventListener('click', () => {
  void connect(store, window.buildingSimulator.restartCore)
})

void connect(store, window.buildingSimulator.startCore)

void showStage(document.body, store)

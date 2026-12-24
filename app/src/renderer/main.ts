import { showStage } from './stage-view'
import './style.css'

const root = document.querySelector('#app')
if (!root) throw new Error('index.html has no #app element')

const heading = document.createElement('h1')
heading.textContent = 'Building Simulator'
root.replaceChildren(heading)

showStage(document.body).catch((error: unknown) => {
  console.error('The 3D view could not start:', error)
  const problem = document.createElement('p')
  problem.setAttribute('role', 'alert')
  problem.textContent = 'The 3D view could not start. Check that hardware acceleration is on.'
  root.append(problem)
})

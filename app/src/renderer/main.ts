import './style.css'

const root = document.querySelector('#app')
if (!root) throw new Error('index.html has no #app element')

const heading = document.createElement('h1')
heading.textContent = 'Building Simulator'
root.replaceChildren(heading)

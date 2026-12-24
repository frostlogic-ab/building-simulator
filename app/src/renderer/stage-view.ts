import { EquipmentView } from './equipment/equipment-view'
import type { Look } from './scene/fade'
import { loadMaterials } from './scene/materials'
import { Stage } from './scene/stage'
import { createTestScene, type TestScene } from './scene/test-scene'
import type { Building } from './state/building'
import type { Store } from './state/store'
import './stage-view.css'

/** A day in January with little daylight, as in the 3D design. */
const DAY = '2026-01-20'

const clock = (minutes: number) =>
  `${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`

const WALLS: Record<string, { front: Look; shell: Look }> = {
  Solid: { front: 'solid', shell: 'solid' },
  'Open front': { front: 'glass', shell: 'solid' },
  Glass: { front: 'glass', shell: 'glass' },
}
/** From where the whole building is looked at. */
const FROM = [-0.32, 0.3, 1] as const

const FIRST_WALLS = 'Open front'

/**
 * Fills `host` with the 3D stage and its test scene, and adds a panel to try the light and the
 * walls. The scene keeps out of the padding of `host`, where the bars of the app are. The canvas says which renderer draws in `data-renderer` as soon as it can be seen. When 3D
 * does not work on this computer, a message says so.
 */
export async function showStage(host: HTMLElement, store: Store): Promise<void> {
  try {
    await fill(host, store)
  } catch (error) {
    console.error('The 3D view could not start:', error)
    const problem = document.createElement('p')
    problem.id = 'stage-problem'
    problem.setAttribute('role', 'alert')
    problem.textContent = 'The 3D view could not start. Check that hardware acceleration is on.'
    host.append(problem)
  }
}

async function fill(host: HTMLElement, store: Store): Promise<void> {
  const canvas = document.createElement('canvas')
  canvas.id = 'stage'
  canvas.setAttribute('role', 'img')
  canvas.setAttribute(
    'aria-label',
    'A room in 3D. Drag to look around, and scroll to move closer or away.',
  )
  host.prepend(canvas)

  const { forceWebGL } = window.buildingSimulator
  const [stage, materials] = await Promise.all([
    Stage.create(canvas, { forceWebGL }),
    loadMaterials(),
  ])
  const scene = createTestScene(materials)
  const equipment = new EquipmentView(stage, materials, store)
  // Until the app shows the building itself, the equipment stands on the roof of the test scene.
  equipment.installation.object.rotation.y = Math.PI
  equipment.installation.object.position.set(6.2, 0.02, -5.5)
  canvas.setAttribute('aria-describedby', equipment.description.id)
  canvas.after(equipment.description)
  const panel = createPanel(stage, scene)
  host.append(panel)

  stage.show(scene)
  equipment.update(await firstMoment(store))
  store.subscribe(() => {
    if (store.building) equipment.update(store.building)
  })
  const keepRoomForPanel = () => {
    const { paddingLeft, paddingTop, paddingBottom } = getComputedStyle(host)
    stage.rig.setInsets({
      left: Number.parseFloat(paddingLeft),
      right: panel.offsetWidth,
      top: Number.parseFloat(paddingTop),
      bottom: Number.parseFloat(paddingBottom),
    })
  }
  keepRoomForPanel()
  new ResizeObserver(keepRoomForPanel).observe(panel)
  stage.rig.flyTo(scene.bounds.clone().union(equipment.bounds), FROM, 0)
  addViews(panel, stage, equipment, store)
  stage.start()
  await frames(stage, 3)
  canvas.dataset['renderer'] = stage.rendererName
}

/** Waits until the core has sent the building. */
function firstMoment(store: Store): Promise<Building> {
  return new Promise((resolve) => {
    if (store.building) {
      resolve(store.building)
      return
    }
    const stop = store.subscribe(() => {
      if (!store.building) return
      stop()
      resolve(store.building)
    })
  })
}

/** Waits until so many frames are drawn. */
function frames(stage: Stage, count: number): Promise<void> {
  return new Promise((resolve) => {
    let left = count
    const stop = stage.onFrame(() => {
      if (left-- > 0) return
      stop()
      resolve()
    })
  })
}

function createPanel(stage: Stage, scene: TestScene): HTMLElement {
  const panel = document.createElement('aside')
  panel.id = 'stage-panel'
  panel.setAttribute('aria-label', '3D view')

  const time = document.createElement('input')
  time.type = 'range'
  time.id = 'time-of-day'
  time.min = '0'
  time.max = String(24 * 60 - 5)
  time.step = '5'
  time.value = String(12 * 60)
  const shownTime = document.createElement('output')
  const label = document.createElement('label')
  label.htmlFor = time.id
  label.textContent = 'Time of day'
  const timeOfDay = document.createElement('div')
  timeOfDay.append(label, shownTime, time)
  const setTime = () => {
    const text = clock(time.valueAsNumber)
    shownTime.textContent = text
    time.setAttribute('aria-valuetext', text)
    stage.setTime(`${DAY}T${text}:00`)
  }
  time.addEventListener('input', setTime)
  setTime()

  const walls = document.createElement('fieldset')
  const legend = document.createElement('legend')
  legend.textContent = 'Walls'
  walls.append(legend)
  for (const [name, looks] of Object.entries(WALLS)) {
    const choice = document.createElement('input')
    choice.type = 'radio'
    choice.name = 'walls'
    choice.addEventListener('change', () => {
      stage.fades.fade(scene.front, looks.front)
      stage.fades.fade(scene.shell, looks.shell)
    })
    if (name === FIRST_WALLS) {
      choice.checked = true
      stage.fades.set(scene.front, looks.front)
      stage.fades.set(scene.shell, looks.shell)
    }
    const choiceLabel = document.createElement('label')
    choiceLabel.append(choice, name)
    walls.append(choiceLabel)
  }

  panel.append(timeOfDay, walls)
  return panel
}

/**
 * Adds buttons that fly to the whole building and to each air handling unit. The walls turn to
 * glass for a unit, so that nothing stands in front of it.
 */
function addViews(panel: HTMLElement, stage: Stage, equipment: EquipmentView, store: Store): void {
  const first = stage.rig.view
  const views = document.createElement('fieldset')
  const legend = document.createElement('legend')
  legend.textContent = 'Look at'
  views.append(legend)
  const addView = (name: string, walls: string, fly: () => void) => {
    const button = document.createElement('button')
    button.type = 'button'
    button.textContent = name
    button.addEventListener('click', () => {
      const labels = [...panel.querySelectorAll('label')]
      labels.find(({ textContent }) => textContent === walls)?.click()
      fly()
    })
    views.append(button)
  }
  addView('Whole building', FIRST_WALLS, () => {
    stage.rig.fly(first)
  })
  for (const { id, name, type } of store.building?.model.equipment ?? []) {
    if (type !== 'ahu') continue
    addView(name, 'Glass', () => {
      equipment.lookAt(id)
    })
  }
  panel.append(views)
}

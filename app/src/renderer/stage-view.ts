import { BuildingView, type Walls } from './building/building-view'
import { EquipmentView } from './equipment/equipment-view'
import { FlowsView } from './flows/flows-view'
import { RoomColours } from './flows/room-colours'
import { loadMaterials } from './scene/materials'
import { Stage } from './scene/stage'
import type { Building } from './state/building'
import type { Store } from './state/store'
import type { View } from './ui/view'
import './stage-view.css'

const WALLS: Record<string, Walls> = {
  Solid: { front: 'solid', shell: 'solid' },
  'Open front': { front: 'glass', shell: 'solid' },
  Glass: { front: 'glass', shell: 'glass' },
}
const FIRST_WALLS = 'Open front'

/**
 * Fills `host` with the 3D stage and the building in `store`, and adds a panel to look through the
 * walls. What `view` has chosen is highlighted, and the rest fades. The building keeps out of the padding of `host`, where the bars of the app are. The canvas
 * says which renderer draws in `data-renderer` as soon as the building can be seen. When 3D does not
 * work on this computer, a message says so.
 */
export async function showStage(host: HTMLElement, store: Store, view: View): Promise<void> {
  try {
    await fill(host, store, view)
  } catch (error) {
    console.error('The 3D view could not start:', error)
    const problem = document.createElement('p')
    problem.id = 'stage-problem'
    problem.setAttribute('role', 'alert')
    problem.textContent = 'The 3D view could not start. Check that hardware acceleration is on.'
    host.append(problem)
  }
}

async function fill(host: HTMLElement, store: Store, chosen: View): Promise<void> {
  const canvas = document.createElement('canvas')
  canvas.id = 'stage'
  canvas.setAttribute('role', 'img')
  canvas.setAttribute(
    'aria-label',
    'The building in 3D. Drag to look around, and scroll to move closer or away.',
  )
  host.prepend(canvas)

  const { forceWebGL } = window.buildingSimulator
  const [stage, materials] = await Promise.all([
    Stage.create(canvas, { forceWebGL }),
    loadMaterials(),
  ])
  const view = new BuildingView(stage, materials)
  const equipment = new EquipmentView(stage, materials, store)
  const flows = new FlowsView(stage, equipment, store)
  const roomColours = new RoomColours(stage)
  const { panel, walls } = createPanel(view)
  const descriptions = [equipment.description, flows.description]
  canvas.after(view.labels.element, ...descriptions)
  canvas.setAttribute('aria-describedby', descriptions.map(({ id }) => id).join(' '))
  host.append(panel)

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

  const show = (building: Building) => {
    view.update(building)
    equipment.update(building)
    flows.update(building)
    roomColours.update(building)
  }
  show(await firstMoment(store))
  store.subscribe(() => {
    if (store.building) show(store.building)
  })
  const showSystem = () => {
    const { system } = chosen
    for (const it of [view, equipment, flows, roomColours]) it.setSystem(system)
    // One system is always seen through the walls.
    walls.disabled = system === 'air' || system === 'heat' || system === 'temp'
  }
  showSystem()
  chosen.subscribe(showSystem)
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

function createPanel(view: BuildingView): { panel: HTMLElement; walls: HTMLFieldSetElement } {
  const panel = document.createElement('aside')
  panel.id = 'stage-panel'
  panel.setAttribute('aria-label', '3D view')

  const walls = document.createElement('fieldset')
  const legend = document.createElement('legend')
  legend.textContent = 'Walls'
  walls.append(legend)
  for (const [name, looks] of Object.entries(WALLS)) {
    const choice = document.createElement('input')
    choice.type = 'radio'
    choice.name = 'walls'
    choice.checked = name === FIRST_WALLS
    choice.addEventListener('change', () => {
      view.setWalls(looks)
    })
    const choiceLabel = document.createElement('label')
    choiceLabel.append(choice, name)
    walls.append(choiceLabel)
  }

  panel.append(walls)
  return { panel, walls }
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

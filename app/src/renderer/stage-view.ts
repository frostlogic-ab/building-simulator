import { type Box3, Vector3 } from 'three/webgpu'
import { BuildingView, type Walls } from './building/building-view'
import { EquipmentView } from './equipment/equipment-view'
import { FlowsView } from './flows/flows-view'
import { RoomColours } from './flows/room-colours'
import { loadMaterials } from './scene/materials'
import type { Place } from './placing/place'
import { PlacingView } from './placing/placing-view'
import { Picker } from './scene/pick'
import { Stage } from './scene/stage'
import type { Building } from './state/building'
import type { Store } from './state/store'
import { html } from './ui/dom'
import { Labels } from './ui/labels'
import { createLookAt } from './ui/look-at'
import { isSame, type Placing, type Selection, type View } from './ui/view'
import './stage-view.css'

const WALLS: Record<string, Walls> = {
  Solid: { front: 'solid', shell: 'solid' },
  'Open front': { front: 'glass', shell: 'solid' },
  Glass: { front: 'glass', shell: 'glass' },
}
const FIRST_WALLS = 'Open front'

/**
 * Fills `host` with the 3D stage and the building in `store`, and adds a panel to `side` to look
 * through the walls and at one thing. What the user selects there or in the picture is in `view`. The building
 * keeps out of the padding of `host`, where the bars of the app are. `place` puts equipment where the
 * user has chosen. The canvas says which renderer
 * draws in `data-renderer` as soon as the building can be seen. When 3D does not work on this
 * computer, a message says so.
 */
export async function showStage(
  host: HTMLElement,
  store: Store,
  view: View,
  side: HTMLElement,
  place: (placing: Placing, place: Place) => void,
): Promise<void> {
  try {
    await fill(host, store, view, side, place)
  } catch (error) {
    console.error('The 3D view could not start:', error)
    const problem = document.createElement('p')
    problem.id = 'stage-problem'
    problem.setAttribute('role', 'alert')
    problem.textContent = 'The 3D view could not start. Check that hardware acceleration is on.'
    host.append(problem)
  }
}

async function fill(
  host: HTMLElement,
  store: Store,
  view: View,
  side: HTMLElement,
  place: (placing: Placing, place: Place) => void,
): Promise<void> {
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
  const rooms = new BuildingView(stage, materials)
  const equipment = new EquipmentView(stage, materials, store)
  const flows = new FlowsView(stage, equipment, store)
  const roomColours = new RoomColours(stage)

  const lookAt = (selection: Selection | null) => {
    if (!selection) rooms.lookAtAll()
    else if (selection.kind === 'room') rooms.lookInto(selection.id)
    else equipment.lookAt(selection.id)
  }
  const list = createLookAt(view, (selection) => {
    // The user may have looked away since it was chosen.
    if (isSame(selection, view.selected)) lookAt(selection)
    else view.selected = selection
  })
  const walls = createWalls(rooms)
  const panel = html('aside', { id: 'stage-panel', 'aria-label': '3D view' }, walls, list.element)

  const targets = () => [...rooms.rooms, ...equipment.targets]
  const picker = new Picker(canvas, stage.rig.camera, {
    targets,
    selected: () => view.selected,
    choose: (selection) => {
      view.selected = selection
    },
    isOff: () => view.placing !== null,
  })
  const placing = new PlacingView(stage, materials, canvas, view, {
    building: () => store.building,
    front: () => rooms.front,
    place,
  })
  const labels = new Labels(stage.rig.camera, {
    building: () => store.building,
    system: () => view.system,
    selected: () => view.selected,
    hovered: () => picker.hovered,
    tagged: () => [
      ...rooms.rooms.map(({ kind, id, corner }) => ({ kind, id, at: corner })),
      ...equipment.targets.map(({ kind, id, box }) => ({ kind, id, at: above(box) })),
    ],
    sensors: (id) => equipment.get(id)?.sensors ?? [],
    area: () => stage.rig.free,
    choose: (selection) => {
      view.selected = selection
    },
  })
  const descriptions = [equipment.description, flows.description]
  canvas.after(picker.element, labels.element, placing.element, ...descriptions)
  canvas.setAttribute('aria-describedby', descriptions.map(({ id }) => id).join(' '))
  side.append(panel)

  const keepRoomForPanels = () => {
    const { paddingLeft, paddingRight, paddingTop, paddingBottom } = getComputedStyle(host)
    stage.rig.setInsets({
      left: Number.parseFloat(paddingLeft),
      right: Number.parseFloat(paddingRight),
      top: Number.parseFloat(paddingTop),
      bottom: Number.parseFloat(paddingBottom),
    })
  }
  keepRoomForPanels()
  // The panels are narrower in a narrow window.
  new ResizeObserver(keepRoomForPanels).observe(host)

  let followed = view.selected
  let isPlacing = false
  const highlight = () => {
    const { selected, system } = view
    const unit = selected?.kind === 'equipment' ? selected.id : null
    rooms.setSystem(system)
    equipment.setSystem(system)
    flows.show(system, unit)
    roomColours.show(system === 'temp' && unit === null)
    // One system, and what stands in no room, is always seen through the walls.
    const isOutside = equipment.targets.some((it) => it.id === unit && it.room === undefined)
    walls.disabled = isOutside || ['air', 'heat', 'temp'].includes(system)
  }
  highlight()
  view.subscribe(() => {
    highlight()
    const { selected } = view
    const wasPlacing = isPlacing
    isPlacing = view.placing !== null
    if (isSame(selected, followed) && isPlacing === wasPlacing) return
    const isNew = !isSame(selected, followed)
    followed = selected
    // Equipment in a room hangs or stands there, so its room stays.
    const isInRoom = equipment.targets.some((it) => isSame(it, selected) && it.room !== undefined)
    // The floors must be seen to choose a place on one.
    rooms.setOpen(isInRoom || isPlacing ? 'room' : (selected?.kind ?? null))
    rooms.setCleared(isInRoom)
    equipment.select(selected?.kind === 'equipment' ? selected.id : null)
    if (isNew) lookAt(selected)
  })
  addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && !event.defaultPrevented) view.selected = null
  })

  const show = (building: Building) => {
    rooms.update(building)
    equipment.update(building)
    flows.update(building)
    roomColours.update(building)
    list.update(targets())
    // What was selected may have been taken away.
    if (!targets().some((target) => isSame(target, view.selected))) view.selected = null
  }
  show(await firstMoment(store))
  store.subscribe(() => {
    if (store.building) show(store.building)
  })
  // After the camera has moved
  stage.onFrame((seconds) => {
    picker.tick(seconds)
    labels.tick(seconds)
  })
  stage.start()
  await frames(stage, 3)
  canvas.dataset['renderer'] = stage.rendererName
}

/** Where the tag of a piece of equipment is. */
const above = ({ min, max }: Box3): Vector3 =>
  new Vector3((min.x + max.x) / 2, max.y + 0.15, (min.z + max.z) / 2)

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

/** Lets the user look through the walls. */
function createWalls(view: BuildingView): HTMLFieldSetElement {
  const walls = html('fieldset', { class: 'walls' }, html('legend', {}, 'Walls'))
  for (const [name, looks] of Object.entries(WALLS)) {
    const choice = html('input', { type: 'radio', name: 'walls' })
    choice.checked = name === FIRST_WALLS
    choice.addEventListener('change', () => {
      view.setWalls(looks)
    })
    walls.append(html('label', {}, choice, name))
  }
  return walls
}

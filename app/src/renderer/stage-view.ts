import { type Box3, Matrix4, Vector3 } from 'three/webgpu'
import { BuildingView } from './building/building-view'
import { EquipmentView } from './equipment/equipment-view'
import { typeOf } from './equipment/type'
import { createFilmView, type FilmParts } from './film/film-view'
import { cyclesOf, sideWith } from './flows/cycle'
import { FlowsView } from './flows/flows-view'
import { RoomColours } from './flows/room-colours'
import { loadMaterials } from './scene/materials'
import type { Place } from './placing/place'
import { PlacingView } from './placing/placing-view'
import { type PartTarget, Picker } from './scene/pick'
import { Stage } from './scene/stage'
import type { Building } from './state/building'
import type { Store } from './state/store'
import { createCutOpen } from './ui/cut-open'
import { html } from './ui/dom'
import { createBuildingTours, type TourParts } from './ui/building-tour'
import { Labels } from './ui/labels'
import { createLookAt } from './ui/look-at'
import { isSame, type Placing, type Selection, type View } from './ui/view'
import './stage-view.css'

/**
 * Fills `host` with the 3D stage and the building in `store`, and adds a panel to `side` to look at one
 * thing and to cut the building open. What the user selects there or in the picture is in `view`. The building
 * keeps out of the padding of `host`, where the bars of the app are. `place` puts equipment where the
 * user has chosen, and `film` is what the film view and the tours need. The canvas says which renderer
 * draws in `data-renderer` as soon as the building can be seen, and in `data-projection` how the camera
 * sees it: a matrix, column by column. When 3D does not work on this computer, a message says so.
 */
export async function showStage(
  host: HTMLElement,
  store: Store,
  view: View,
  side: HTMLElement,
  place: (placing: Placing, place: Place) => void,
  film: FilmParts & TourParts,
): Promise<void> {
  try {
    await fill(host, store, view, side, place, film)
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
  film: FilmParts & TourParts,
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
    else equipment.lookAt(selection.id, rooms.front)
  }
  const list = createLookAt(view, (selection) => {
    // The user may have looked away since it was chosen.
    if (isSame(selection, view.selected)) lookAt(selection)
    else view.selected = selection
  })
  const cutOpen = createCutOpen(view)
  const panel = html(
    'aside',
    { id: 'stage-panel', 'aria-label': '3D view' },
    list.element,
    cutOpen.element,
  )

  const targets = () => [...rooms.rooms, ...equipment.targets]
  const levels = new Map<string, number>()
  /** On which floor something is: that of its room, or else where it stands. */
  const levelOf = ({ kind, id }: Selection): number => {
    const known = levels.get(`${kind} ${id}`)
    if (known !== undefined) return known
    const it = targets().find((target) => isSame(target, { kind, id }))
    const roomId = kind === 'room' ? id : it?.room
    const room = rooms.rooms.find((target) => target.id === roomId)
    const level = room?.level ?? rooms.levelAt(it?.box.min.y ?? 0)
    levels.set(`${kind} ${id}`, level)
    return level
  }
  const isShown = (it: Selection) => rooms.isShown(levelOf(it))
  /** The refrigerant circuits of the equipment that is selected. */
  const cycles = () =>
    store.building && view.selected?.kind === 'equipment'
      ? cyclesOf(store.building, view.selected.id)
      : []
  /** The parts that these circuits pass, also those in other equipment. */
  const partsOfCycles = (): PartTarget[] => {
    const all = new Set(cycles().flatMap(({ sides }) => sides.flatMap(({ parts }) => parts)))
    return [...all].flatMap((id) => {
      const [owner = '', part = ''] = id.split('/')
      const box = equipment.get(owner)?.parts.get(part)
      return box ? [{ id, box }] : []
    })
  }
  const picker = new Picker(canvas, stage.rig.camera, {
    targets: () => targets().filter(isShown),
    selected: () => view.selected,
    choose: (selection) => {
      view.selected = selection
    },
    parts: partsOfCycles,
    pointedPart: () => view.pointedPart,
    pointAt: (part) => {
      view.pointedPart = part
    },
    isOff: () => view.placing !== null || view.isBorrowed,
  })
  const placing = new PlacingView(stage, materials, canvas, view, {
    building: () => store.building,
    rooms: () =>
      (store.building?.model.rooms ?? []).filter(({ id }) => isShown({ kind: 'room', id })),
    front: () => rooms.front,
    place,
  })
  let filmView: ReturnType<typeof createFilmView> = { covered: () => [] }
  const labels = new Labels(stage.rig.camera, {
    building: () => store.building,
    system: () => view.system,
    selected: () => view.selected,
    hovered: () => picker.hovered,
    tagged: () => [
      // A film has captions instead, except for the temperature of each room.
      ...(view.isFilming && view.system !== 'temp' ? [] : rooms.rooms)
        .filter(isShown)
        .flatMap((room) => {
          const at = rooms.tagPlaceOf(room)
          return at ? [{ kind: room.kind, id: room.id, at, end: room.end }] : []
        }),
      ...(view.isFilming ? [] : equipment.targets)
        .filter(isShown)
        .map(({ kind, id, box }) => ({ kind, id, at: above(box) })),
    ],
    // At a stop of a tour, the text beside the picture has the values.
    sensors: (id) =>
      view.isFilming || view.tourStop !== null ? [] : (equipment.get(id)?.sensors ?? []),
    corners: (id) => {
      const model = equipment.get(id)
      return model?.labelsBeside ? cornersOf(model.bounds) : []
    },
    area: () => stage.rig.free,
    covered: () => filmView.covered(),
    choose: (selection) => {
      if (!view.isBorrowed) view.selected = selection
    },
  })
  const people = html('p', { id: 'people-in-3d', class: 'visually-hidden' })
  const descriptions = [equipment.description, flows.description, people]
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
    const { pointedPart } = view
    const sides = cycles().flatMap((cycle) => sideWith(cycle, pointedPart) ?? [])
    flows.light(sides.length > 0 ? new Set(sides.flatMap((side) => side.flows)) : null)
    roomColours.show(system === 'temp' && unit === null, (id) => isShown({ kind: 'room', id }))
    rooms.setFrontClosed(view.isFrontClosed)
    // One system, and what stands in no room, is always seen through the walls.
    const isOutside = equipment.targets.some((it) => it.id === unit && it.room === undefined)
    cutOpen.setLocked(isOutside || ['air', 'heat', 'cool', 'el', 'water', 'temp'].includes(system))
  }
  highlight()
  /**
   * What is selected must be in the picture: it cuts the building open, or gets its floor back. Gives
   * whether `view` was changed for that.
   */
  const keepInPicture = (): boolean => {
    const { selected, topFloor } = view
    if (!selected) return false
    const level = levelOf(selected)
    const isAway = topFloor !== null && level > topFloor
    if (isSame(selected, followed)) {
      // The user has cut its floor away.
      if (isAway) view.selected = null
      return isAway
    }
    const isBehind =
      selected.kind === 'room' && rooms.rooms.some((it) => isSame(it, selected) && it.isBehind)
    const wanted =
      isBehind || (isAway && level < rooms.floors.length) ? level : isAway ? null : topFloor
    if (wanted === topFloor) return false
    view.topFloor = wanted
    return true
  }
  let cutAt = view.topFloor
  view.subscribe(() => {
    if (keepInPicture()) return
    const { selected, topFloor } = view
    const isCut = topFloor !== cutAt
    cutAt = topFloor
    rooms.setTopFloor(topFloor)
    highlight()
    if (isCut && !selected && !followed) rooms.lookAtAll()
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
  let stop = view.tourStop
  view.subscribe(() => {
    if (view.tourStop === stop) return
    stop = view.tourStop
    const { selected } = view
    if (selected?.kind !== 'equipment') return
    const step = store.building && typeOf(store.building.model, selected.id)?.tour?.[stop ?? -1]
    if (step) equipment.lookAtParts(selected.id, step)
    else lookAt(selected)
  })
  addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && !event.defaultPrevented) view.selected = null
  })

  const show = (building: Building) => {
    rooms.update(building)
    if (people.textContent !== rooms.peopleInWords) people.textContent = rooms.peopleInWords
    equipment.update(building)
    levels.clear()
    cutOpen.update(rooms.floors)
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
  const projection = new Matrix4()
  let shownProjection = ''
  // After the camera has moved
  stage.onFrame((seconds) => {
    picker.tick(seconds)
    labels.tick(seconds)
    const { projectionMatrix, matrixWorldInverse } = stage.rig.camera
    projection.multiplyMatrices(projectionMatrix, matrixWorldInverse)
    const now = projection.elements.join(' ')
    if (now !== shownProjection) canvas.dataset['projection'] = shownProjection = now
  })
  stage.start()
  await frames(stage, 3)
  filmView = createFilmView(host, stage, rooms, store, view, film, keepRoomForPanels)
  createBuildingTours(host, stage, rooms, store, view, film)
  canvas.dataset['renderer'] = stage.rendererName
}

/** Where the tag of a piece of equipment is. */
const cornersOf = ({ min, max }: Box3): Vector3[] =>
  [min.x, max.x].flatMap((x) =>
    [min.y, max.y].flatMap((y) => [min.z, max.z].map((z) => new Vector3(x, y, z))),
  )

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

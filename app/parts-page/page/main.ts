import { Box3, Group, type Object3D, SpotLight, Vector3 } from 'three/webgpu'
import oneRoom from '../../../buildings/one-room/equipment.json'
import { createAhu } from '../../src/renderer/equipment/ahu'
import type { Readings } from '../../src/renderer/equipment/model'
import { PARTS, partNamed } from '../../src/renderer/equipment/parts'
import type { PartRequest, Status } from '../../src/renderer/equipment/parts/part'
import { TYPES } from '../../src/renderer/equipment/type'
import { box, Parts, type Point } from '../../src/renderer/scene/geometry'
import { loadMaterials, type Materials } from '../../src/renderer/scene/materials'
import { Stage } from '../../src/renderer/scene/stage'
import type { Equipment } from '../../src/shared/api'
import './style.css'

const UNIT = 'air-handling-unit'

/** What the address asks for, for example `?part=fan&position=60&size=2&status=frost`. */
const wanted = new URLSearchParams(location.search)

function find(selector: string): Element {
  const element = document.querySelector(selector)
  if (!element) throw new Error(`index.html has no ${selector}`)
  return element
}
const panel = find('#panel') as HTMLElement
const canvas = find('#stage') as HTMLCanvasElement

const heading = document.createElement('h1')
heading.textContent = '3D parts'
const seen = document.createElement('p')
seen.id = 'seen'

function choice(name: string, id: string, options: readonly string[], first: string) {
  const select = document.createElement('select')
  select.append(...options.map((option) => new Option(option.replaceAll('-', ' '), option)))
  const value = wanted.get(id)
  select.value = value !== null && options.includes(value) ? value : first
  const label = document.createElement('label')
  label.append(name, select)
  panel.append(label)
  return select
}

function slider(name: string, id: string, [min, max, step]: Point, first: number, unit: string) {
  const input = document.createElement('input')
  Object.assign(input, { type: 'range', min, max, step })
  input.value = wanted.get(id) ?? String(first)
  const output = document.createElement('output')
  const show = () => {
    output.textContent = `${input.value}${unit}`
  }
  input.addEventListener('input', show)
  show()
  const label = document.createElement('label')
  label.append(name, output, input)
  panel.append(label)
  return input
}

panel.append(heading)
const names = [UNIT, ...Object.keys(PARTS)]
const part = choice('Part', 'part', names, UNIT)
const position = slider('Speed, or how far open', 'position', [0, 100, 1], 100, ' %')
const status = choice('Lamp', 'status', ['running', 'stopped', 'frost'], 'running')
const airFlow = slider('Air flow it is made for', 'air-flow', [50, 1500, 10], 150, ' l/s')
const coilPower = slider('Power of the coil', 'coil-power', [1, 8, 0.5], 4, ' kW')
const byHand = choice('Valve', 'valve', ['motor', 'hand'], 'motor')
panel.append(seen)

interface Shown {
  object: Object3D
  update: (seconds: number) => void
  describe: () => string
}

function createPart(materials: Materials): Shown {
  const flow = airFlow.valueAsNumber
  const scale = (flow / 150) ** 0.325
  const isTall = ['wheel', 'casing'].includes(part.value)
  const request: PartRequest = {
    sizes: { 'air-flow': flow, power: coilPower.valueAsNumber },
    room: {
      length: 1.6 * scale,
      height: (part.value === 'casing' ? 1.15 : isTall ? 0.95 : 0.46) * scale,
      width: (part.value === 'casing' ? 0.8 : 0.72) * scale,
    },
    flow: -1,
    byHand: byHand.value === 'hand',
    doors: [],
  }
  const made = partNamed(part.value)(request, materials)
  return {
    object: made.object,
    update: (seconds) => {
      const share = position.valueAsNumber / 100
      const state = { position: share, status: status.value as Status, frost: share }
      made.show(state, seconds)
    },
    describe: () => made.seen,
  }
}

function createUnit(materials: Materials): Shown {
  const [original] = oneRoom.equipment as unknown as Equipment[]
  const type = TYPES['ahu']
  if (!original || !type) throw new Error('buildings/one-room has no air handling unit')
  const equipment: Equipment = {
    ...original,
    position: { x_m: 0, y_m: 0, z_m: 0 },
    rotation_deg: 0,
    sizes: {
      ...original.sizes,
      'air-flow': { value: airFlow.valueAsNumber, unit: 'l/s' },
      'coil-power': { value: coilPower.valueAsNumber, unit: 'kW' },
    },
  }
  const unit = createAhu(equipment, type, materials)
  const readings: Readings = {
    number: (point) => (point.endsWith('pressure-drop') ? 80 : position.valueAsNumber),
    isOn: (point) => point.endsWith(status.value === 'frost' ? 'frost-alarm' : status.value),
  }
  return {
    object: unit.object,
    update: (seconds) => {
      unit.update(readings, seconds)
    },
    describe: () => unit.describe(),
  }
}

/** A room like a photo studio, just large enough for what stands in it. */
function createStudio(object: Object3D, materials: Materials): { studio: Group; room: Box3 } {
  const around = new Box3().setFromObject(object)
  const size = around.getSize(new Vector3())
  const reach = Math.max(size.x, size.y, size.z)
  const { x, z } = around.getCenter(new Vector3())
  const floor = around.min.y - 0.002
  const wide = reach * 9
  const back = z - reach * 2.2
  const above = floor + reach * 2.4

  const parts = new Parts()
  parts.add('dark', box(wide, 0.02, wide), [x, floor - 0.012, z])
  parts.add('dark', box(wide, reach * 5, 0.02), [x, floor + reach * 2.5, back])
  const studio = new Group()
  for (const side of [-1, 1]) {
    const at: Point = [x + side * reach * 0.8, above, z + reach * 1.1]
    parts.add('lamp', box(reach * 0.9, 0.01, reach * 0.3), at)
    const lamp = new SpotLight(0xfff0de, 11 * reach * reach, 0, 0.8, 1, 2)
    lamp.position.set(...at)
    lamp.target.position.set(x, floor, z)
    lamp.castShadow = true
    lamp.shadow.mapSize.set(2048, 2048)
    lamp.shadow.camera.near = reach * 0.2
    lamp.shadow.camera.far = reach * 6
    lamp.shadow.bias = -0.001
    lamp.shadow.normalBias = 0.012 * reach
    lamp.shadow.radius = 4
    studio.add(lamp, lamp.target)
  }
  studio.add(parts.build(materials))
  const room = new Box3(
    new Vector3(x - wide / 2, floor - 0.1, back),
    new Vector3(x + wide / 2, floor + reach * 5, z + wide / 2),
  )
  return { studio, room }
}

const [stage, materials] = await Promise.all([
  Stage.create(canvas, { forceWebGL: wanted.get('renderer') === 'webgl' }),
  loadMaterials(),
])
// The low winter sun would shine straight into the studio.
stage.setSky('2026-01-20T22:00:00', 0)
stage.rig.setInsets({ right: panel.offsetWidth })

let shown: Shown
function show(moveCamera: boolean): void {
  shown = part.value === UNIT ? createUnit(materials) : createPart(materials)
  shown.update(0)
  // The camera cannot come very close, so something small is shown larger than it is.
  const size = new Box3().setFromObject(shown.object).getSize(new Vector3())
  shown.object.scale.setScalar(Math.max(1, 1.2 / Math.max(size.x, size.y, size.z)))
  shown.object.updateMatrixWorld(true)
  const { studio, room } = createStudio(shown.object, materials)
  const bounds = new Box3().setFromObject(shown.object)
  stage.show({ object: new Group().add(shown.object, studio), bounds, rooms: [], workspace: room })
  if (!moveCamera) return
  // For example `&from=0.5,0.3,1` to look from the right, and `&zoom=2` to come closer.
  const [x = -0.45, y = 0.32, z = 1] = (wanted.get('from') ?? '')
    .split(',')
    .filter(Boolean)
    .map(Number)
  stage.rig.flyTo(bounds, [x, y, z], { seconds: 0 })
  const { position: at, target } = stage.rig.view
  const zoom = Number(wanted.get('zoom') ?? 1)
  const [tx = 0, ty = 0, tz = 0] = (wanted.get('at') ?? '').split(',').filter(Boolean).map(Number)
  const to: Point = [target[0] + tx, target[1] + ty, target[2] + tz]
  const away = at.map((value, i) => (value - (target[i] ?? 0)) / zoom)
  stage.rig.fly(
    {
      position: [to[0] + (away[0] ?? 0), to[1] + (away[1] ?? 0), to[2] + (away[2] ?? 0)],
      target: to,
    },
    0,
  )
}
show(true)

part.addEventListener('change', () => {
  show(true)
})
byHand.addEventListener('change', () => {
  show(true)
})
for (const size of [airFlow, coilPower]) {
  size.addEventListener('input', () => {
    show(false)
  })
}

let frames = 0
stage.onFrame((seconds) => {
  shown.update(seconds)
  const text = shown.describe()
  if (seen.textContent !== text) seen.textContent = text
  if (++frames % 60 === 0) canvas.dataset['scale'] = String(stage.resolutionScale)
  if (frames === 3) canvas.dataset['renderer'] = stage.rendererName
})
stage.start()

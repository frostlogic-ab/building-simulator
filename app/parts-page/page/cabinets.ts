// Shows the cabinets of buildings/cabinets as the core has calculated them, without the core and without
// the store around them. The address says what: `?moment=defrosting&open=tall-freezer-1`.
//
// - `moment` is one of those in tests/fixtures/cabinets.jsonl: running, defrosting, stopped or tooWarm.
// - `open` is the cabinet that is opened, and `look` one that is only looked at.
// - `from=0.5,0.3,1` looks from the right, `zoom=2` comes closer, and `at=0,-0.5,0` moves what is in the
//   middle of the picture.
import { Box3, SpotLight, Vector3 } from 'three/webgpu'
import recording from '../../tests/fixtures/cabinets.jsonl?raw'
import { EquipmentView } from '../../src/renderer/equipment/equipment-view'
import { FlowsView } from '../../src/renderer/flows/flows-view'
import { box, Parts } from '../../src/renderer/scene/geometry'
import { loadMaterials } from '../../src/renderer/scene/materials'
import { Stage } from '../../src/renderer/scene/stage'
import { firstMoment, type StateMessage } from '../../src/renderer/state/building'
import type { Store } from '../../src/renderer/state/store'
import type { Model } from '../../src/shared/api'
import './style.css'

const wanted = new URLSearchParams(location.search)
const numbers = (name: string, usual: readonly number[]): number[] =>
  wanted.get(name)?.split(',').map(Number) ?? [...usual]

const recorded = Object.assign(
  {},
  ...recording
    .trimEnd()
    .split('\n')
    .map((line) => JSON.parse(line) as object),
) as Record<string, StateMessage> & { model: Model }
const moment = recorded[wanted.get('moment') ?? 'running'] ?? recorded['running']
if (!moment) throw new Error('The recording is empty')
const building = firstMoment(recorded.model, moment)
/** Only what the views ask the store for. */
const store = {
  building,
  status: 'running',
  smoothed: (point: string) => {
    const values = building.points.get(point)
    const value = values?.true_value ?? values?.measured
    return typeof value === 'number' ? value : undefined
  },
} as unknown as Store

const canvas = document.querySelector<HTMLCanvasElement>('#stage')
const seen = document.querySelector('#seen')
if (!canvas || !seen) throw new Error('cabinets.html is not complete')
const [stage, materials] = await Promise.all([
  Stage.create(canvas, { forceWebGL: wanted.get('renderer') === 'webgl' }),
  loadMaterials(),
])
// The low winter sun would shine straight into the cabinets.
stage.setSky('2026-01-20T22:00:00', 0)
const equipment = new EquipmentView(stage, materials, store)
const flows = new FlowsView(stage, equipment, store)

const floor = new Parts().add('tile', box(44, 0.02, 24), [22, -0.012, -8]).build(materials)
for (const [x, z] of [
  [4, -5],
  [14, -5],
  [8, 0],
  [30, 0],
] as const) {
  const lamp = new SpotLight(0xfff0de, 260, 0, 1.1, 1, 2)
  lamp.position.set(x, 7, z)
  lamp.target.position.set(x, 0, z - 5)
  floor.add(lamp, lamp.target)
}
const space = new Box3(new Vector3(0, 0, -20), new Vector3(44, 4, 4))
stage.show({ object: floor, bounds: space, rooms: [], workspace: space })
equipment.update(building)
flows.update(building)

const open = wanted.get('open')
equipment.select(open)
flows.show('all', open)
const model = equipment.get(open ?? wanted.get('look') ?? '')
const bounds = model?.bounds ?? space
const [x = 0, y = 0, z = 1] = numbers('from', [-0.3, 0.27, 1])
stage.rig.flyTo(bounds, [x, y, z], { seconds: 0 })
const { position, target } = stage.rig.view
const zoom = Number(wanted.get('zoom') ?? 1)
const aside = numbers('at', [0, 0, 0])
const to = target.map((value, i) => value + (aside[i] ?? 0))
const at = to.map((value, i) => value + ((position[i] ?? 0) - (target[i] ?? 0)) / zoom)
const point = (values: number[]) => [values[0] ?? 0, values[1] ?? 0, values[2] ?? 0] as const
stage.rig.fly({ position: point(at), target: point(to) }, 0)
let frames = 0
stage.onFrame(() => {
  seen.textContent = model?.describe() ?? ''
  if (++frames === 3) canvas.dataset['renderer'] = stage.rendererName
})
stage.start()

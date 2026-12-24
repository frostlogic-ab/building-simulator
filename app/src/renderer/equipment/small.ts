import { Matrix4, Vector3 } from 'three/webgpu'
import type { Equipment } from '../../shared/api'
import { box, cylinder, Parts, roundedBox } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { type EquipmentModel, type PlacedPart, type Port, standInPlace, type Way } from './model'
import { partNamed } from './parts'
import { type EquipmentType, sizesOf } from './type'

/** From a pipe that goes up to one that lies along x, with what was in front on top. */
const LYING = new Matrix4().makeBasis(
  new Vector3(0, 0, 1),
  new Vector3(1, 0, 0),
  new Vector3(0, 1, 0),
)

/**
 * A valve that a hand opens and shuts, in a pipe that lies along x. `side` is where the water
 * comes from: 1 is the right.
 */
export function createShutOffValve(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
  side: 1 | -1,
): EquipmentModel {
  const [shape] = type.look.shapes
  const [body] = type.body
  if (!shape || !body) throw new Error('A shut-off valve needs one part')
  const { width_m: length, height_m: height, depth_m: width } = type.look.size
  const diameter = equipment.sizes?.['diameter']?.value
  const sizes = sizesOf(body, equipment)
  if (typeof diameter === 'number') sizes['diameter'] = diameter
  const made = partNamed(shape.shape)(
    { sizes, room: { length, height, width }, flow: 1, byHand: true, doors: [] },
    materials,
  )
  const { object, extent } = made
  object.name = shape.shape
  object.applyMatrix4(LYING)
  const up = shape.position.z_m
  object.position.y = up

  const still = new Parts()
  const half = extent.height / 2
  // What holds the pipe on both sides
  for (const end of [-1, 1]) {
    still.add(
      'galvanised',
      cylinder(extent.width * 0.42, 0.012, 24),
      [end * (half + 0.03), up, 0],
      [0, 0, Math.PI / 2],
    )
  }
  const group = still.build(materials)
  group.add(object)
  const parts: PlacedPart[] = [{ ...shape, made }]
  const [inlet, outlet] = ['inlet', 'outlet']
  const ports: Record<string, Port> = {
    [inlet]: { at: [side * half, up, 0], towards: [side, 0, 0] },
    [outlet]: { at: [-side * half, up, 0], towards: [-side, 0, 0] },
  }
  const diameterInMetres = (sizes['diameter'] ?? 16) / 1000
  const ways = Object.fromEntries(
    Object.keys(body.paths).map((path): [string, Way] => [
      `${body.id}/${path}`,
      {
        medium: 'water',
        route: [
          [side * half, up, 0],
          [-side * half, up, 0],
        ],
        radius: diameterInMetres / 2,
        bend: 0,
        isOpen: false,
      },
    ]),
  )
  return standInPlace(equipment, type, group, parts, ports, ways)
}

/** What is thinner than this hangs on a wall, and has no frame to stand on. */
const THIN = 0.05

/** Equipment without shapes is a plain box. Its pipes leave through the top. */
export function createPlainBox(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const { width_m: w, height_m: h, depth_m: d } = type.look.size
  const still = new Parts()
  if (d < THIN) {
    still.add('white', roundedBox(w, h, d, 0.004), [0, h / 2, 0])
    still.add('black', box(w * 0.7, h * 0.35, 0.002), [0, h * 0.66, d / 2 + 0.0005])
  } else {
    still.add('casing', roundedBox(w, h - 0.03, d, 0.012), [0, h / 2 + 0.005, 0])
    still.add('frame', roundedBox(w - 0.03, 0.03, d - 0.03, 0.004), [0, 0.015, 0])
  }
  const water = type.connections.filter(({ medium }) => medium === 'water')
  const ports = Object.fromEntries(
    water.map(({ id }, i): [string, Port] => {
      const x = ((i + 0.5) / water.length - 0.5) * w * 0.8
      still.add('brass', cylinder(0.017, 0.02, 6), [x, h, 0])
      return [id, { at: [x, h, 0], towards: [0, 1, 0] }]
    }),
  )
  return standInPlace(equipment, type, still.build(materials), [], ports)
}

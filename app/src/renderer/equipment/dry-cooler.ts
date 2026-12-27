import type { Equipment } from '../../shared/api'
import { box, cylinder, type Point, roundedBox } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { Assembly, portAcross } from './assembly'
import type { EquipmentModel, Mouth } from './model'
import { count } from './parts/shapes'
import type { EquipmentType } from './type'

const PIPE = 0.027
/** From one fin to the next in the picture. */
const FINS = 0.059
const LEGS = 0.48

/**
 * A long box on legs, with fins along both sides and fans on top. The outdoor air comes in at the
 * sides and leaves upwards, so it has no ducts.
 */
export function createDryCooler(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const it = new Assembly(equipment, type, materials)
  const { still } = it
  const { width_m: width, depth_m: depth } = it.size
  const [w, d] = [width - 0.1, depth - 0.1]
  const fans = it.putAll(
    'axial-fan',
    { length: 1.24, height: 1.24, width: 0.13 },
    { turn: [-Math.PI / 2, 0, 0] },
  )
  const [low, high] = [LEGS, 1.24]
  const [tall, middle] = [high - low, (high + low) / 2]
  for (const x of [-1, 1]) {
    for (const z of [-1, 1]) {
      const at = [x * (w / 2 - 0.05), LEGS / 2, z * (d / 2 - 0.05)] as const
      still.add('frame', box(0.06, LEGS, 0.06), at)
      still.add('black', box(0.16, 0.02, 0.16), [at[0], 0.01, at[2]])
    }
    still.add('casing', roundedBox(0.05, tall, d, 0.012), [x * (w / 2 - 0.025), middle, 0])
  }
  still.add('casing', box(w, 0.03, d), [0, low + 0.015, 0])
  still.add('frame', box(w + 0.02, 0.05, d + 0.04), [0, high + 0.012, 0])
  it.mark('coil', { length: w, height: tall, width: d })
  // The coil on each long side
  const across = Math.floor((w - 0.16) / FINS)
  for (const side of [-1, 1]) {
    const z = side * (d / 2 - 0.05)
    still.add('dark', box(w - 0.1, tall - 0.1, 0.02), [0, middle, z - side * 0.04])
    for (const i of count(across + 1)) {
      still.add('aluminium', box(0.012, tall - 0.12, 0.05), [
        (i / across - 0.5) * (w - 0.16),
        middle,
        z,
      ])
    }
    for (const y of [low + 0.05, high - 0.05]) still.add('casing', box(w, 0.05, 0.08), [0, y, z])
  }
  for (const x of [-w / 6, w / 6]) {
    for (const side of [-1, 1]) {
      still.add('casing', box(0.05, tall, 0.085), [x, middle, side * (d / 2 - 0.05)])
    }
  }

  const coil = type.body.find((part) => part.type === 'heating-coil')
  const fan = type.body.find((part) => part.type === 'fan')
  const water = coil?.paths['water']
  if (coil && water) {
    const pipe = { medium: 'water', radius: PIPE } as const
    const [into, from] = [water.from, water.to].map((id): Point => [
      portAcross(type.connections, id) * width,
      it.size.height_m,
      0,
    ]) as [Point, Point]
    // Down behind the fans at one end, along the coil, and up again at the other end
    const back = -d / 2 - 0.03
    const [upper, lower] = [high - 0.12, low + 0.14]
    const end = w / 2 - 0.12
    const [first, last] = [Math.sign(into[0]) * end, Math.sign(from[0]) * end]
    it.pipe(
      `${coil.id}/water`,
      [into, [into[0], into[1], back], [into[0], upper, back], [first, upper, back]],
      pipe,
      0,
    )
    for (const [k, y] of [upper, middle, lower].entries()) {
      const isBack = k % 2 === 1
      const [a, b] = isBack ? [last, first] : [first, last]
      it.flow(
        `${coil.id}/water`,
        [
          [a, y, back],
          [b, y, back],
        ],
        pipe,
        [k / 3, (k + 1) / 3],
      )
      still.add('copper', cylinder(PIPE * 0.7, 2 * end, 14).rotateZ(Math.PI / 2), [0, y, back])
      if (k < 2) {
        const next = [upper, middle, lower][k + 1] ?? y
        it.pipe(
          `${coil.id}/water`,
          [
            [b, y, back],
            [b, next, back],
          ],
          pipe,
          1,
        )
      }
    }
    it.pipe(
      `${coil.id}/water`,
      [
        [last, lower, back],
        [last, lower, back - 0.09],
        [from[0], lower, back - 0.09],
        [from[0], from[1], back - 0.09],
        from,
      ],
      pipe,
      1,
    )
    it.portOnTop(water.from, into, PIPE)
    it.portOnTop(water.to, from, PIPE)
  }

  const [comes, leaves] = [coil?.paths['air']?.from, fan?.paths['air']?.to]
  const radius = (fans[0]?.made.extent.length ?? 1) / 2
  const sides = [-1, 1].flatMap((side) =>
    [-0.3, 0.3].map((share): Mouth => ({
      at: [share * w, middle, (side * d) / 2],
      towards: [0, 0, side],
      radius: tall * 0.7,
    })),
  )
  const tops = fans.map((shown): Mouth => {
    const [x, y, z] = it.placeOf(shown)
    return { at: [x, y + 0.08, z], towards: [0, 1, 0], radius }
  })
  if (comes !== undefined) {
    it.ports[comes] = { at: [0, middle, d / 2], towards: [0, 0, 1], openings: sides }
  }
  if (leaves !== undefined) {
    it.ports[leaves] = { at: [0, high, 0], towards: [0, 1, 0], openings: tops }
  }
  return it.build()
}

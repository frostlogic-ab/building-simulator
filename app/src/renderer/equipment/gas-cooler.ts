import type { Equipment } from '../../shared/api'
import { box, cylinder, type Point, roundedBox } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { Assembly, portAcross } from './assembly'
import type { Branch, EquipmentModel, Mouth } from './model'
import { ALONG_X, bend, count } from './parts/shapes'
import type { EquipmentType } from './type'

/** The radius of the pipes in metres: to and from it, and through its fins. */
const [PIPE, TUBE] = [0.021, 0.013]
/** From one fin to the next in the picture. */
const FINS = 0.0594
/** How high its legs are, and where its fans are. */
const [LEGS, DECK] = [0.48, 1.25]
/** How often the refrigerant goes from one end to the other on each long side. */
const PASSES = 3

/**
 * A long casing on legs, with fins along both sides and fans on top. The outdoor air comes in through the
 * fins and leaves upwards, so it has no ducts. The refrigerant comes in at the top of one end, and
 * goes down from tube to tube.
 */
export function createGasCooler(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const it = new Assembly(equipment, type, materials)
  it.labelsBeside = true
  const { still } = it
  const { width_m: width, depth_m: depth, height_m: height } = it.size
  const [w, d] = [width - 0.1, depth - 0.16]
  const fans = it.putAll(
    'axial-fan',
    { length: 1.54, height: 1.54, width: 0.13 },
    { turn: [-Math.PI / 2, 0, 0] },
  )
  const [tall, middle] = [DECK - LEGS, (DECK + LEGS) / 2]
  it.mark('coil', { length: w, height: tall, width: d })

  for (const x of [-1, -1 / 3, 1 / 3, 1]) {
    for (const z of [-1, 1]) {
      const at = [x * (w / 2 - 0.12), LEGS / 2, z * (d / 2 - 0.1)] as const
      still.add('frame', box(0.07, LEGS, 0.07), at)
      still.add('black', box(0.2, 0.02, 0.2), [at[0], 0.01, at[2]])
    }
  }
  still.add('casing', roundedBox(w, tall, d - 0.14, 0.03), [0, middle, 0])
  still.add('frame', box(w + 0.02, 0.05, d + 0.04), [0, DECK, 0])
  still.add('casing', box(w, 0.04, d), [0, LEGS + 0.02, 0])
  // Each fan stands on a ring that guides its air.
  for (const fan of fans) {
    const [x, , z] = it.placeOf(fan)
    const r = fan.made.extent.length / 2
    still.add('black', cylinder(r * 1.01, 0.05, 48), [x, DECK + 0.03, z])
  }
  const [face, across] = [d / 2 - 0.035, Math.floor((w - 0.2) / FINS)]
  for (const side of [-1, 1]) {
    still.add('dark', box(w - 0.1, tall - 0.1, 0.02), [0, middle, side * (face - 0.03)])
    for (const i of count(across + 1)) {
      const x = (i / across - 0.5) * (w - 0.2)
      still.add('aluminium', box(0.012, tall - 0.12, 0.05), [x, middle, side * face])
    }
    for (const x of [-1, 1]) {
      still.add('casing', box(0.08, tall, 0.09), [x * (w / 2 - 0.04), middle, side * face])
    }
  }

  const coil = type.body.find((part) => part.type === 'air-condenser')
  const fan = type.body.find((part) => part.type === 'fan')
  const path = coil?.paths['refrigerant']
  if (coil && path) {
    const way = `${coil.id}/refrigerant`
    const pipe = (radius: number) => ({ medium: 'refrigerant', radius }) as const
    const top = (id: string): Point => [portAcross(type.connections, id) * width, height, 0]
    const [into, from] = [top(path.from), top(path.to)]
    const far = w / 2 - 0.12
    const [start, end] = [Math.sign(into[0]) * far, Math.sign(from[0]) * far]
    const level = (pass: number) => DECK - 0.17 - (pass * (tall - 0.3)) / (PASSES - 1)
    const [upper, lower] = [level(0), level(PASSES - 1)]
    const over = height - 0.09
    for (const side of [-1, 1]) {
      const z = side * (d / 2 + 0.005)
      // Over the edge at one end, to and fro through the fins, and up again at the other end
      it.pipe(
        way,
        [into, [into[0], over, 0], [into[0], over, z], [start, over, z], [start, upper, z]],
        pipe(PIPE),
        0,
      )
      for (const pass of count(PASSES)) {
        const y = level(pass)
        const [a, b] = pass % 2 === 0 ? [start, end] : [end, start]
        const done: Branch['done'] = [pass / PASSES, (pass + 1) / PASSES]
        it.flow(
          way,
          [
            [a, y, z],
            [b, y, z],
          ],
          pipe(TUBE),
          done,
        )
        still.add('cutCopper', cylinder(TUBE, 2 * far, 14), [0, y, z], ALONG_X)
        if (pass === PASSES - 1) continue
        const next = level(pass + 1)
        const turn = bend((y - next) / 2, TUBE).rotateY(b > 0 ? Math.PI / 2 : -Math.PI / 2)
        still.add('copper', turn, [b, (y + next) / 2, z])
      }
      it.pipe(
        way,
        [
          [end, lower, z],
          [end + Math.sign(end) * 0.14, lower, z],
          [end + Math.sign(end) * 0.14, over, z],
          [from[0], over, z],
          [from[0], over, 0],
          from,
        ],
        pipe(PIPE),
        1,
      )
    }
    it.portOnTop(path.from, into, PIPE)
    it.portOnTop(path.to, from, PIPE)
    const front = d / 2 + 0.005
    it.measured[path.from] = [
      [start, over, front],
      [start, upper, front],
    ]
    it.measured[path.to] = [
      [end + Math.sign(end) * 0.14, over, front],
      [end + Math.sign(end) * 0.14, lower, front],
    ]
  }
  it.measured['outdoor-temperature'] = [[w / 2, middle + 0.1, d / 2 - 0.2]]

  const [comes, leaves] = [coil?.paths['air']?.from, fan?.paths['air']?.to]
  const radius = (fans[0]?.made.extent.length ?? 1) / 2
  const sides = [-1, 1].flatMap((side) =>
    [-0.33, 0, 0.33].map((share): Mouth => ({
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
    it.ports[leaves] = { at: [0, DECK, 0], towards: [0, 1, 0], openings: tops }
  }
  return it.build()
}

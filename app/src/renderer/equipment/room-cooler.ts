import type { Equipment } from '../../shared/api'
import { box, type Point, roundedBox } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { Assembly } from './assembly'
import type { EquipmentModel } from './model'
import { count } from './parts/shapes'
import type { EquipmentType } from './type'

const PIPE = 0.02

/** Whether it is a cabinet that cools the air of its own room with cold water and fans. */
export const isRoomCooler = ({ body, connections }: EquipmentType): boolean =>
  body.some(({ type }) => type === 'cooling-coil') &&
  body.some(({ type }) => type === 'fan') &&
  connections.every(({ medium }) => medium !== 'air')

/**
 * A dark cabinet with a grille in front. The fans at the top take in the warm air of the room, and it
 * leaves through the grille when the coil behind that has cooled it.
 */
export function createRoomCooler(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const it = new Assembly(equipment, type, materials)
  const { still, doors } = it
  const { width_m: width, height_m: height, depth_m: depth } = it.size
  const [w, h, d] = [width - 0.08, height - 0.1, depth - 0.1]
  const front = d / 2
  const [wall, floor] = [0.02, 0.06]
  still.add('frame', box(w - 0.04, floor, d - 0.04), [0, floor / 2, 0])
  still.add('dark', roundedBox(w, wall, d, 0.006), [0, floor + h - wall / 2, 0])
  still.add('dark', roundedBox(w, wall, d, 0.006), [0, floor + wall / 2, 0])
  still.add('dark', box(w, h, wall), [0, floor + h / 2, -d / 2 + wall / 2])
  for (const side of [-1, 1]) {
    still.add('dark', box(wall, h, d), [side * (w / 2 - wall / 2), floor + h / 2, 0])
  }
  const fans = it.putAll(
    'axial-fan',
    { length: 0.44, height: 0.44, width: 0.1 },
    { turn: [0, Math.PI, 0] },
  )
  const [, fanY] = fans[0] ? it.placeOf(fans[0]) : [0, h * 0.8, 0]
  const [coil] = it.putAll(
    'coil',
    { length: d * 0.5, height: h * 0.42, width: w - 0.12 },
    {
      turn: [0, Math.PI / 2, 0],
    },
  )
  const [valve] = it.putAll('valve', { length: 0.2, height: 0.3, width: 0.2 })
  const panelY = it.shapes('controller-box').map((shape) => it.placeOf(shape)[1])[0] ?? h * 0.6
  it.putAll('controller-box', { length: 0.3, height: 0.38, width: 0.1 }, { scale: 0.8 })

  // The front: a plate with the fans, one with the screen, and the grille
  const [grilleLow, grilleHigh] = [floor + 0.08, panelY - 0.2]
  const plateTop = fanY - 0.24
  doors.add('dark', box(w - 0.01, plateTop - grilleHigh, 0.014), [
    0,
    (plateTop + grilleHigh) / 2,
    front,
  ])
  doors.add('dark', box(w - 0.01, floor + h - fanY - 0.22, 0.014), [
    0,
    (floor + h + fanY + 0.22) / 2,
    front,
  ])
  const slats = Math.max(1, Math.floor((grilleHigh - grilleLow) / 0.06))
  for (const i of count(slats)) {
    const y = grilleLow + ((i + 0.5) / slats) * (grilleHigh - grilleLow)
    doors.add('steel', box(w - 0.08, 0.024, 0.02).rotateX(0.5), [0, y, front - 0.005])
  }
  for (const side of [-1, 1]) {
    doors.add('black', box(0.03, grilleHigh - floor, 0.02), [
      side * (w / 2 - 0.02),
      (grilleHigh + floor) / 2,
      front,
    ])
  }

  const body = (kind: string) => type.body.find((part) => part.type === kind)
  const [cooling, control, fan] = ['cooling-coil', 'control-valve', 'fan'].map(body)
  const [comes, leaves] = [control?.paths['water']?.from, cooling?.paths['water']?.to]
  const { inlet, outlet } = valve?.joints ?? {}
  const [into, from] = [coil?.joints['inlet'], coil?.joints['outlet']]
  if (
    cooling &&
    control &&
    inlet &&
    outlet &&
    into &&
    from &&
    comes !== undefined &&
    leaves !== undefined
  ) {
    const water = { medium: 'water', radius: PIPE } as const
    // The routes in the building files end here: the cold water comes in on top, and leaves up the side.
    const right = width / 2 - 0.15
    const a: Point = [right, height, 0]
    it.pipe(
      `${control.id}/water`,
      [
        a,
        [right, height - 0.16, 0],
        [right, height - 0.16, inlet[2]],
        [inlet[0], height - 0.16, inlet[2]],
        inlet,
      ],
      water,
      0,
    )
    it.flow(`${control.id}/water`, [inlet, outlet], water, [0, 1])
    it.pipe(
      `${cooling.id}/water`,
      [outlet, [outlet[0], into[1], outlet[2]], [outlet[0], into[1], into[2]], into],
      water,
      0,
    )
    const [cx, cy] = it.placeOf(coil as NonNullable<typeof coil>)
    const plane = coil ? it.placeOf(coil)[2] + coil.made.extent.length / 2 : front - 0.16
    const wide = w * 0.36
    it.flow(
      `${cooling.id}/water`,
      [
        [cx + wide, cy + h * 0.14, plane],
        [cx - wide, cy + h * 0.14, plane],
        [cx - wide, cy, plane],
        [cx + wide, cy, plane],
        [cx + wide, cy - h * 0.14, plane],
        [cx - wide, cy - h * 0.14, plane],
      ],
      { medium: 'water', radius: 0.014 },
      [0, 1],
    )
    const b: Point = [-width / 2 - 0.002, height, 0]
    it.pipe(
      `${cooling.id}/water`,
      [from, [b[0], from[1], from[2]], [b[0], from[1], b[2]], b],
      water,
      1,
    )
    it.portOnTop(comes, a, PIPE)
    it.portOnTop(leaves, b, PIPE)
  }

  const air = { medium: 'air', radius: 0.3, bend: 0.2, isOpen: true } as const
  const grille = (grilleLow + grilleHigh) / 2
  if (cooling) {
    it.ways[`${cooling.id}/air`] = {
      ...air,
      route: [
        [0, fanY, front],
        [0, fanY, 0],
        [0, grille, 0],
        [0, grille, front],
      ],
    }
  }
  if (fan) {
    it.ways[`${fan.id}/air`] = {
      ...air,
      route: [
        [0, grille, 0],
        [0, grille, front],
      ],
      branches: [],
      blows: {
        from: [-0.25, 0.25].map((share) => ({
          at: [share * w, grille, front + 0.04],
          towards: [0, 0, 1],
          radius: 0.3,
        })),
        back: [0, fanY, front + 0.05],
      },
    }
  }
  return it.build()
}

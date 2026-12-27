import type { Equipment } from '../../shared/api'
import { box, cylinder, type Point, roundedBox } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import { Assembly, portAcross } from './assembly'
import type { EquipmentModel } from './model'
import { ALONG_X, ring } from './parts/shapes'
import type { BodyPart, EquipmentType } from './type'

/** The radius of the pipes for each state of the refrigerant, in metres. */
const [SUCTION, DISCHARGE, LIQUID] = [0.022, 0.015, 0.012]
/** From the top of the rack to where the hot gas of all compressors meets, and how far behind them that is. */
const [HOT_DOWN, HOT_BEHIND] = [0.2, 0.28]
/** The housing with the condenser: how far it is from the back, how deep and how high. */
const HOUSING = { back: 0.03, depth: 0.62, height: 0.68 }

const ofType = ({ body }: EquipmentType, kind: string): BodyPart[] =>
  body.filter(({ type }) => type === kind)

/** Whether it compresses refrigerant for evaporators elsewhere, and gives the heat to air of its own. */
export const isRefrigerationPlant = (type: EquipmentType): boolean =>
  ofType(type, 'compressor').length > 0 &&
  ofType(type, 'air-condenser').length === 1 &&
  ofType(type, 'receiver').length === 1 &&
  type.connections.some(({ medium }) => medium === 'refrigerant')

/**
 * Compressors on a shelf of an open rack, with the receiver below them. The condenser stands in a
 * duct behind it, where a fan draws outdoor air through.
 */
export function createRefrigerationPlant(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const it = new Assembly(equipment, type, materials)
  const { width_m: width, height_m: height, depth_m: depth } = it.size
  const [receiverBody] = ofType(type, 'receiver')
  const [condenserBody] = ofType(type, 'air-condenser')
  const compressors = it.putAll('compressor', { length: 0.84, height: 0.44, width: 0.44 })
  const [receiver] = it.putAll('receiver', { length: 1.25, height: 0.36, width: 0.36 })
  it.putAll('controller-box', { length: 0.4, height: 0.5, width: 0.2 }, { scale: 1.3 })
  it.putAll('gauge', { length: 0.1, height: 0.1, width: 0.05 }, { scale: 1.2 })
  addRack(it, width, height, depth)

  const middle = -depth / 2 + HOUSING.back + HOUSING.depth / 2
  const [condenser] = it.putAll('coil', {
    length: 0.12,
    height: HOUSING.height - 0.04,
    width: HOUSING.depth - 0.04,
  })
  it.putAll(
    'axial-fan',
    { length: HOUSING.depth - 0.08, height: HOUSING.height - 0.08, width: 0.12 },
    // It blows to the right, out of the rack.
    { turn: [0, Math.PI / 2, 0] },
  )
  addAir(it, type, middle, condenser ? it.placeOf(condenser) : [0, 0.5, middle])
  if (!receiver || !condenser || !receiverBody || !condenserBody) return it.build()

  const top = (id: string): Point => [portAcross(type.connections, id) * width, height, 0]
  const pipe = (radius: number) => ({ medium: 'refrigerant', radius }) as const
  const [coilX, coilY, coilZ] = it.placeOf(condenser)
  const hot = height - HOT_DOWN
  // Beside the coil, on the side where its headers are
  const entry: Point = [coilX - 0.09, coilY + HOUSING.height * 0.36, coilZ + HOUSING.depth * 0.4]

  for (const [i, compressor] of compressors.entries()) {
    const path = type.body.find(({ id }) => id === compressor.part)?.paths['refrigerant']
    const { inlet, outlet } = compressor.joints
    if (!path || !inlet || !outlet) continue
    const from = top(path.from)
    // Each cold pipe comes down from its port in a plane of its own.
    const level = height - 0.1 - i * 0.05
    it.pipe(
      `${compressor.part ?? ''}/refrigerant`,
      [from, [from[0], level, 0], [inlet[0], level, 0], [inlet[0], level, inlet[2]], inlet],
      pipe(SUCTION),
      0,
    )
    it.flow(
      `${compressor.part ?? ''}/refrigerant`,
      [
        inlet,
        [inlet[0], inlet[1] - 0.12, inlet[2]],
        [outlet[0], outlet[1] - 0.12, outlet[2]],
        outlet,
      ],
      pipe(DISCHARGE),
      [0, 1],
    )
    it.portOnTop(path.from, from, SUCTION)
    const behind = outlet[2] - HOT_BEHIND
    it.pipe(
      `${compressor.part ?? ''}/refrigerant`,
      [
        outlet,
        [outlet[0], hot, outlet[2]],
        [outlet[0], hot, behind],
        [width / 2 - 0.12, hot, behind],
        [width / 2 - 0.12, entry[1] + 0.12, behind],
        [entry[0], entry[1] + 0.12, behind],
        [entry[0], entry[1] + 0.12, entry[2]],
        entry,
      ],
      pipe(DISCHARGE),
      1,
    )
  }

  const { inlet: enters, outlet: leaves } = receiver.joints
  if (!enters || !leaves) return it.build()
  const drained: Point = [entry[0], coilY - HOUSING.height * 0.34, entry[2]]
  it.flow(`${condenserBody.id}/refrigerant`, [entry, drained], pipe(0.032), [0, 1])
  it.pipe(
    `${condenserBody.id}/refrigerant`,
    [drained, [drained[0], drained[1], enters[2]], [drained[0], enters[1], enters[2]], enters],
    pipe(LIQUID),
    1,
  )
  const liquid = receiverBody.paths['refrigerant']?.to ?? ''
  const up = top(liquid)
  it.pipe(
    `${receiverBody.id}/refrigerant`,
    [
      leaves,
      [leaves[0] - 0.06, leaves[1], leaves[2]],
      [leaves[0] - 0.06, 0.24, leaves[2]],
      [width / 2 - 0.05, 0.24, leaves[2]],
      [width / 2 - 0.05, height - 0.08, leaves[2]],
      [up[0], height - 0.08, leaves[2]],
      [up[0], height - 0.08, 0],
      up,
    ],
    pipe(LIQUID),
    1,
  )
  it.portOnTop(liquid, up, LIQUID)
  return it.build()
}

/** A base with four posts, the shelf that carries the compressors, and rails on top. */
function addRack(it: Assembly, width: number, height: number, depth: number): void {
  const { still } = it
  const [w, d] = [width - 0.1, depth - 0.1]
  const shelf = height / 2
  still.add('frame', box(w, 0.08, d), [0, 0.06, 0])
  // Only its front half, because the duct of the condenser comes down behind it.
  still.add('frame', box(w - 0.02, 0.04, d * 0.46), [0, shelf + 0.02, d * 0.27])
  for (const x of [-1, 1]) {
    for (const z of [-1, 1]) {
      const at = [x * (w / 2 - 0.025), height / 2, z * (d / 2 - 0.025)] as const
      still.add('frame', box(0.05, height - 0.1, 0.05), at)
    }
    still.add('frame', box(0.05, 0.05, d), [x * (w / 2 - 0.025), height - 0.025, 0])
  }
  for (const z of [-1, 1]) {
    still.add('frame', box(w, 0.05, 0.05), [0, height - 0.025, z * (d / 2 - 0.025)])
  }
}

/** The way of the outdoor air: from above into a housing, through the condenser, and out at the right. */
function addAir(
  it: Assembly,
  { connections, body }: EquipmentType,
  middle: number,
  [coilX, coilY]: Point,
): void {
  const { still, doors } = it
  const { width_m: width, height_m: height } = it.size
  const air = (direction: string) =>
    connections.find((port) => port.medium === 'air' && port.direction === direction)?.id
  const [comes, leaves] = [air('in'), air('out')]
  const radius = HOUSING.depth / 2 - 0.01
  const inletX = coilX - radius - 0.13
  const [low, high] = [coilY - HOUSING.height / 2, coilY + HOUSING.height / 2]
  const [left, right] = [inletX - radius, width / 2]
  const [wide, x] = [right - left, (left + right) / 2]
  still.add('galvanised', box(wide, 0.02, HOUSING.depth), [x, low, middle])
  still.add('galvanised', box(right - coilX + 0.08, 0.02, HOUSING.depth), [
    (right + coilX - 0.08) / 2,
    high,
    middle,
  ])
  still.add('galvanised', box(wide, HOUSING.height, 0.015), [x, coilY, middle - HOUSING.depth / 2])
  still.add('galvanised', box(0.015, HOUSING.height, HOUSING.depth), [left, coilY, middle])
  doors.add('acrylic', roundedBox(wide, HOUSING.height, 0.012, 0.004), [
    x,
    coilY,
    middle + HOUSING.depth / 2,
  ])
  // The duct goes on from the top of the rack down to the housing.
  still.add('galvanised', cylinder(radius, height - high, 40), [
    inletX,
    (height + high) / 2,
    middle,
  ])
  still.add('galvanised', ring(radius * 0.99, radius + 0.02, 0.03), [right - 0.02, coilY, middle])
  still.add('black', cylinder(radius * 0.96, 0.006, 40), [right - 0.03, coilY, middle], ALONG_X)

  const start: Point = [inletX, height, middle]
  const end: Point = [right, coilY, middle]
  if (comes) it.ports[comes] = { at: start, towards: [0, 1, 0] }
  if (leaves) it.ports[leaves] = { at: end, towards: [1, 0, 0] }
  const way = { medium: 'air', radius: radius * 0.8, bend: radius, isOpen: true } as const
  const [coil, fan] = ['air-condenser', 'fan'].map((kind) => body.find(({ type }) => type === kind))
  if (coil) {
    it.ways[`${coil.id}/air`] = {
      ...way,
      route: [
        [inletX, high, middle],
        [inletX, coilY, middle],
        [coilX + 0.1, coilY, middle],
      ],
    }
  }
  if (fan) it.ways[`${fan.id}/air`] = { ...way, route: [[coilX + 0.1, coilY, middle], end] }
}

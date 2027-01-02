import type { Equipment } from '../../shared/api'
import { FOAM } from '../building/routes'
import { box, cylinder, type Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'
import type { JoinedPart } from './assembled'
import { Assembly, portAcross } from './assembly'
import type { Branch, EquipmentModel } from './model'
import type { BodyPart, EquipmentType } from './type'

/** The radius of the pipes, in metres: what all compressors of one kind share, and what one has. */
const [COLD, COLDER, HOT, LIQUID] = [0.036, 0.026, 0.028, 0.018]
const [TO_ONE, FROM_ONE, SMALL] = [0.018, 0.015, 0.012]

/** Where the long pipes of the rack lie: how high, and how far in front of the middle. */
const CHILLED_GAS = { y: 1.68, z: 0.3 }
const FROZEN_GAS = { y: 1.68, z: 0.46 }
const HOT_GAS = { y: 1.88, z: -0.4 }
const BETWEEN = { y: 1.58, z: -0.16 }
const TO_ROOF = { y: 1.72, z: -0.52 }
/** The shelf that carries the compressors, and where it ends on the right, beside the cabinet. */
const SHELF = { top: 1.03, left: -1.97, right: 0.86 }

const ofType = ({ body }: EquipmentType, kind: string): BodyPart[] =>
  body.filter(({ type }) => type === kind)

/**
 * A rack with its compressors on a shelf: those for chilled goods on the left, and the smaller ones for
 * frozen goods in another colour. Below them are the receiver and the oil separator, and at the right
 * end the cabinet with the controller.
 */
export function createCo2Plant(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
): EquipmentModel {
  const it = new Assembly(equipment, type, materials)
  it.labelsBeside = true
  const { width_m: width, height_m: height, depth_m: depth } = it.size
  addRack(it, width, height, depth)

  const ends = (id: string) => type.body.find((part) => part.id === id)?.paths['refrigerant']
  // The compressors that press into the suction of the others are the first of two steps.
  const isFirstStep = ({ part = '' }: { part?: string }) =>
    ofType(type, 'compressor').some(({ id }) => ends(id)?.from === ends(part)?.to)
  const compressors = it
    .shapes('piston-compressor')
    .map((shape) =>
      it.put(
        shape,
        { length: 0.38, height: 2 * (it.placeOf(shape)[1] - SHELF.top), width: 0.68 },
        { paint: isFirstStep(shape) ? 'navy' : 'blue' },
      ),
    )
  const [receiver] = it.putAll('receiver', { length: 1.6, height: 0.56, width: 0.56 })
  const [separator] = it.putAll('oil-separator', { length: 0.34, height: 0.84, width: 0.34 })
  const valves = [
    ...it.putAll('expansion-valve', { length: 0.12, height: 0.22, width: 0.08 }),
    ...it.putAll('valve', { length: 0.1, height: 0.2, width: 0.2 }, { scale: 0.6 }),
  ]
  it.putAll('gauge', { length: 0.14, height: 0.14, width: 0.05 }, { scale: 1.45 })
  it.putAll('control-cabinet', { length: 0.95, height: 1.85, width: 0.42 })
  it.putAll('lamp', { length: 0.03, height: 0.03, width: 0.02 })
  addGaugePlate(it)

  const [second, first] = [
    compressors.filter((shown) => !isFirstStep(shown)),
    compressors.filter(isFirstStep),
  ]
  const [lead, lowLead] = [second[0], first[0]]
  if (!receiver || !separator || !lead || !lowLead) return it.build()

  const refrigerant = (id: string | undefined) => `${id ?? ''}/refrigerant`
  const top = (id: string | undefined): Point => [
    portAcross(type.connections, id ?? '') * width,
    height,
    0,
  ]
  const joint = (part: JoinedPart | undefined, id: string): Point => part?.joints[id] ?? [0, 0, 0]
  const copper = (radius: number) => ({ medium: 'refrigerant', radius }) as const
  const cold = (radius: number) => ({ medium: 'refrigerant', radius, foam: FOAM }) as const
  const last = <Item>(items: readonly Item[]): Item | undefined => items.at(-1)
  const x = (part: JoinedPart | undefined) => joint(part, 'inlet')[0]

  // The cold gas comes down from its port into a long pipe in front. Each compressor takes its share
  // there. They start one after the other, so the pipe to each of them moves only when it runs.
  const suction = (
    all: readonly JoinedPart[],
    from: readonly Point[],
    { y, z }: typeof CHILLED_GAS,
    radius: number,
  ) => {
    let before = from
    for (const compressor of all) {
      const inlet = joint(compressor, 'inlet')
      const way = refrigerant(compressor.part)
      const here: Point = [inlet[0], y, z]
      it.pipe(way, [...before, here], cold(radius), 0)
      it.pipe(
        way,
        [here, [inlet[0], y - 0.1, z], [inlet[0], y - 0.1, inlet[2]], inlet],
        copper(TO_ONE),
        0,
      )
      const outlet = joint(compressor, 'outlet')
      const low = inlet[1] - 0.16
      it.flow(
        way,
        [inlet, [inlet[0], low, inlet[2]], [outlet[0], low, outlet[2]], outlet],
        copper(TO_ONE),
        [0, 1],
      )
      before = [here]
    }
  }
  const [chilledGas, frozenGas] = [ends(lead.part ?? '')?.from, ends(lowLead.part ?? '')?.from]
  const [chilledPort, frozenPort] = [top(chilledGas), top(frozenGas)]
  const left = x(lead) - 0.12
  const right = x(last(second)) + 0.24
  const chilledFrom: Point = [chilledPort[0], CHILLED_GAS.y, CHILLED_GAS.z]
  suction(
    second,
    [chilledPort, [chilledPort[0], 1.9, 0], [chilledPort[0], 1.9, CHILLED_GAS.z], chilledFrom],
    CHILLED_GAS,
    COLD,
  )
  const frozenFrom = x(lowLead) - 0.1
  suction(
    first,
    [
      frozenPort,
      [frozenPort[0], 1.9, 0],
      [frozenPort[0], 1.9, FROZEN_GAS.z],
      [frozenFrom, 1.9, FROZEN_GAS.z],
      [frozenFrom, FROZEN_GAS.y, FROZEN_GAS.z],
    ],
    FROZEN_GAS,
    COLDER,
  )
  it.portOnTop(chilledGas ?? '', chilledPort, COLD)
  it.portOnTop(frozenGas ?? '', frozenPort, COLDER)
  it.measured[chilledGas ?? ''] = [
    [x(second[1]) - 0.24, CHILLED_GAS.y, CHILLED_GAS.z],
    [right, CHILLED_GAS.y, CHILLED_GAS.z],
  ]
  it.measured[frozenGas ?? ''] = [
    [frozenFrom - 0.05, FROZEN_GAS.y, FROZEN_GAS.z],
    [x(last(first)), FROZEN_GAS.y, FROZEN_GAS.z],
  ]

  // The first step hands its gas to the second one, at the right end of the pipe in front.
  for (const [i, compressor] of first.entries()) {
    const way = refrigerant(compressor.part)
    const outlet = joint(compressor, 'outlet')
    const here: Point = [outlet[0], BETWEEN.y, BETWEEN.z]
    it.pipe(way, [outlet, [outlet[0], BETWEEN.y, outlet[2]], here], copper(FROM_ONE), 1)
    const next = first[i - 1]
    it.pipe(
      way,
      next
        ? [here, [joint(next, 'outlet')[0], BETWEEN.y, BETWEEN.z]]
        : [
            here,
            [right, BETWEEN.y, BETWEEN.z],
            [right, BETWEEN.y, CHILLED_GAS.z],
            [right, CHILLED_GAS.y, CHILLED_GAS.z],
            [x(last(second)), CHILLED_GAS.y, CHILLED_GAS.z],
          ],
      next ? copper(0.02) : copper(0.022),
      1,
    )
  }

  // The hot gas of the others goes to the oil separator. The one that always runs first is the
  // furthest away, so its gas passes all of the pipe.
  const into = joint(separator, 'inlet')
  for (const compressor of second) {
    const outlet = joint(compressor, 'outlet')
    const here: Point = [outlet[0], HOT_GAS.y, HOT_GAS.z]
    const way = refrigerant(compressor.part)
    it.pipe(way, [outlet, [outlet[0], HOT_GAS.y, outlet[2]], here], copper(FROM_ONE), 1)
    if (compressor !== lead) continue
    const down: Point = [into[0], HOT_GAS.y, HOT_GAS.z]
    it.pipe(way, [here, down, [into[0], into[1], HOT_GAS.z], into], copper(HOT), 1)
  }
  const discharge = ends(lead.part ?? '')?.to ?? ''
  const pipePart = type.body.find(({ id }) => id === separator.part)
  it.measured[discharge] = [
    [x(lead) + 0.15, HOT_GAS.y, HOT_GAS.z],
    [into[0], HOT_GAS.y, HOT_GAS.z],
  ]

  // Through the oil separator, and up behind the compressors to the ports for the roof
  const out = joint(separator, 'outlet')
  const upRight = SHELF.right - 0.09
  const separated = refrigerant(pipePart?.id)
  const inside = it.placeOf(separator)
  it.flow(
    separated,
    [
      into,
      [into[0], into[1], inside[2]],
      [inside[0], 0.4, inside[2]],
      [inside[0], out[1], out[2]],
      out,
    ],
    copper(HOT),
    [0, 1],
  )
  const port = (valve: string, end: 'from' | 'to') => top(ends(valve)?.[end])
  const bypass = port('heat-recovery-bypass', 'to')
  it.pipe(
    separated,
    [
      out,
      [upRight, out[1], out[2]],
      [upRight, out[1], TO_ROOF.z],
      [upRight, TO_ROOF.y, TO_ROOF.z],
      [bypass[0], TO_ROOF.y, TO_ROOF.z],
    ],
    copper(HOT),
    1,
  )

  /** A valve that stands in the pipe below a port. Its lower end is where `low` comes from or goes to. */
  const standing = (
    id: string,
    isUp: boolean,
    portId: string | undefined,
    low: readonly Point[],
  ) => {
    const valve = valves.find(({ part }) => part === id)
    if (!valve) return
    const [above, below] = [joint(valve, 'inlet'), joint(valve, 'outlet')]
    const end = top(portId)
    const way = refrigerant(id)
    const [upper, lower]: Point[][] = [
      [above, end],
      [...low, [below[0], low.at(-1)?.[1] ?? below[1], below[2]], below],
    ]
    it.pipe(way, isUp ? (lower ?? []) : (upper ?? []).toReversed(), copper(LIQUID), 0)
    it.flow(way, isUp ? [below, above] : [above, below], copper(LIQUID), [0, 1])
    it.pipe(way, isUp ? (upper ?? []) : (lower ?? []).toReversed(), copper(LIQUID), 1)
    if (!it.ports[portId ?? '']) it.portOnTop(portId ?? '', end, LIQUID)
  }
  const fromRoof = ends('extra-cooling-bypass')?.from
  const cooled = top(fromRoof)
  const beforeValve: Point = [cooled[0], 1.66, -0.28]
  const recovered = top(ends('heat-recovery-valve-out')?.to)
  standing('heat-recovery-bypass', true, ends('heat-recovery-bypass')?.to, [
    [bypass[0], TO_ROOF.y, TO_ROOF.z],
  ])
  standing('heat-recovery-valve-out', true, ends('heat-recovery-valve-out')?.to, [
    [recovered[0], TO_ROOF.y, TO_ROOF.z],
  ])
  // It joins the pipe to the roof above the valve there.
  standing('heat-recovery-valve-in', false, ends('heat-recovery-valve-in')?.from, [
    [bypass[0], 1.97, 0],
    [bypass[0] + 0.1, 1.97, 0],
    [bypass[0] + 0.1, 1.97, -0.3],
    [bypass[0] + 0.1, 1.64, -0.3],
    [top(ends('heat-recovery-valve-in')?.from)[0], 1.64, -0.3],
  ])
  standing('extra-cooling-bypass', false, fromRoof, [beforeValve, [cooled[0], beforeValve[1], 0]])
  standing('extra-cooling-valve-out', true, ends('extra-cooling-valve-out')?.to, [
    [cooled[0], 1.98, 0],
    [cooled[0], 1.98, -0.1],
    [top(ends('extra-cooling-valve-out')?.to)[0], 1.98, -0.1],
    [top(ends('extra-cooling-valve-out')?.to)[0], 1.78, -0.1],
  ])
  standing('extra-cooling-valve-in', false, ends('extra-cooling-valve-in')?.from, [
    beforeValve,
    [top(ends('extra-cooling-valve-in')?.from)[0], beforeValve[1], beforeValve[2]],
  ])
  it.measured[fromRoof ?? ''] = [
    [cooled[0], height + 0.16, 0],
    [cooled[0], height - 0.5, 0],
  ]

  // Down between two compressors to the valve where the pressure drops, and into the receiver
  const main = valves.find(({ part }) => part === 'high-pressure-valve')
  const [enters, leaves] = [joint(receiver, 'inlet'), joint(receiver, 'outlet')]
  if (main) {
    const way = refrigerant(main.part)
    const [from, to] = [joint(main, 'inlet'), joint(main, 'outlet')]
    const between = (x(first[0]) + x(first[1])) / 2
    const beside = from[0] + 0.1
    it.pipe(
      way,
      [
        beforeValve,
        [between, beforeValve[1], beforeValve[2]],
        [between, 0.86, beforeValve[2]],
        [beside, 0.86, beforeValve[2]],
        [beside, 0.86, from[2]],
        [beside, from[1], from[2]],
        from,
      ],
      copper(LIQUID),
      0,
    )
    it.flow(way, [from, to], copper(LIQUID), [0, 1])
    const dropped: Point[] = [
      to,
      [to[0] - 0.04, to[1], to[2]],
      [to[0] - 0.04, to[1], enters[2]],
      enters,
    ]
    it.pipe(way, dropped, copper(LIQUID), 1)
    it.measured[ends(main.part ?? '')?.to ?? ''] = [
      [
        receiver.made.object.position.x + 0.1,
        enters[1],
        enters[2] + receiver.made.extent.width / 2,
      ],
      [
        receiver.made.object.position.x + 0.5,
        enters[1],
        enters[2] + receiver.made.extent.width / 2,
      ],
    ]
  }

  // The liquid, through the receiver and up behind the rack to its port
  const store = refrigerant(receiver.part)
  const liquid = ends(receiver.part ?? '')?.to
  const liquidPort = top(liquid)
  const outside = leaves[0] - 0.04
  // What is in the tank cannot be seen, and must not stick out at its ends.
  const within = 0.15
  it.flow(
    store,
    [
      [enters[0] - within, enters[1], enters[2]],
      [leaves[0] + within, leaves[1], leaves[2]],
    ],
    copper(receiver.made.extent.height * 0.25),
    [0, 1],
  )
  it.pipe(
    store,
    [
      leaves,
      [outside, leaves[1], leaves[2]],
      [outside, leaves[1], TO_ROOF.z],
      [outside, 1.96, TO_ROOF.z],
      [liquidPort[0], 1.96, TO_ROOF.z],
      [liquidPort[0], 1.96, 0],
      liquidPort,
    ],
    copper(LIQUID),
    1,
  )
  it.portOnTop(liquid ?? '', liquidPort, LIQUID)
  it.measured[liquid ?? ''] = [
    [liquidPort[0], height + 0.4, 0],
    [liquidPort[0], height - 0.4, 0],
  ]

  // The gas above the liquid goes back to the larger compressors through a valve of its own.
  const flash = valves.find(({ part }) => part === 'flash-gas-valve')
  const [middleX, middleY, middleZ] = it.placeOf(receiver)
  const crown = middleY + receiver.made.extent.height / 2
  const outlet = type.body.find((part) => part.type === 'gas-outlet')
  if (flash && outlet) {
    const [from, to] = [joint(flash, 'inlet'), joint(flash, 'outlet')]
    const [beside, high] = [from[0] + 0.05, crown + 0.08]
    it.pipe(
      refrigerant(outlet.id),
      [
        [beside, crown - 0.01, middleZ],
        [beside, high, middleZ],
        [beside, high, from[2]],
        [beside, from[1], from[2]],
        from,
      ],
      copper(SMALL),
      1,
    )
    it.flow(refrigerant(flash.part), [from, to], copper(SMALL), [0, 1])
    it.pipe(
      refrigerant(flash.part),
      [
        to,
        [left - 0.03, to[1], to[2]],
        [left - 0.03, CHILLED_GAS.y, to[2]],
        [left - 0.03, CHILLED_GAS.y, CHILLED_GAS.z],
        chilledFrom,
      ],
      copper(SMALL),
      1,
    )
  }

  // The safety valves, which blow out above the roof when nothing else helps
  const safety = ofType(type, 'safety-valve')
  for (const [part, at] of [
    [safety.find(({ id }) => ends(id)?.from === discharge), [into[0], HOT_GAS.y, HOT_GAS.z]],
    [
      safety.find(({ id }) => ends(id)?.from !== discharge),
      [middleX + 0.35, crown - 0.01, middleZ],
    ],
  ] as const) {
    if (!part) continue
    const [px, py, pz] = at
    const done: Branch['done'] = [0, 1]
    it.flow(refrigerant(part.id), [at, [px, py + 0.1, pz]], copper(0.01), done)
    it.still.add('brass', cylinder(0.016, 0.11, 12), [px, py + 0.055, pz])
    it.still.add('brass', cylinder(0.024, 0.03, 6), [px, py + 0.05, pz])
    it.still.add('red', cylinder(0.014, 0.02, 12), [px, py + 0.12, pz])
  }
  return it.build()
}

/** A base with posts, the shelf that carries the compressors, and rails on top. */
function addRack({ still }: Assembly, width: number, height: number, depth: number): void {
  const [w, d, post] = [width - 0.2, depth - 0.15, 0.06]
  const edge = [w / 2 - post / 2, d / 2 - post / 2] as const
  still.add('frame', box(w, 0.1, d), [0, 0.07, 0])
  for (const x of [-edge[0], SHELF.right, edge[0]]) {
    for (const z of [-edge[1], edge[1]]) {
      still.add('frame', box(post, height - 0.14, post), [x, height / 2 + 0.04, z])
      still.add('black', cylinder(0.05, 0.02, 16), [x, 0.01, z])
    }
    still.add('frame', box(0.05, 0.05, d), [x, height - 0.055, 0])
  }
  still.add('frame', box(SHELF.right - SHELF.left, 0.06, d - 0.05), [
    (SHELF.left + SHELF.right) / 2,
    SHELF.top - 0.03,
    0,
  ])
  for (const z of [-edge[1], edge[1]]) {
    still.add('frame', box(w, 0.05, 0.05), [0, height - 0.055, z])
  }
}

/** The plate that the gauges are on. */
function addGaugePlate(it: Assembly): void {
  const places = it.shapes('gauge').map((shape) => it.placeOf(shape))
  const [first, end] = [places[0], places.at(-1)]
  if (!first || !end) return
  const wide = Math.abs(end[0] - first[0]) + 0.18
  const at: Point = [(first[0] + end[0]) / 2, first[1] - 0.01, first[2] - 0.03]
  it.still.add('dark', box(wide, 0.2, 0.012), at)
}

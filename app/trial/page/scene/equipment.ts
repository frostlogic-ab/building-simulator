import { Group, type Object3D } from 'three/webgpu'
import type { Point } from '../polyline'
import {
  box,
  capsule,
  cylinder,
  plane,
  QUARTER,
  roundedBox,
  Shapes,
  sphere,
  torus,
} from './geometry'
import type { MaterialName, Materials } from './materials'

/** Something that turns. Its angle depends on the time only. */
export interface MovingPart {
  object: Object3D
  turn: (time: number) => void
}

export interface Equipment {
  group: Group
  moving: MovingPart[]
}

const CORNERS = [
  [-1, -1],
  [-1, 1],
  [1, -1],
  [1, 1],
] as const

function plateHeatExchanger(shapes: Shapes, [x, y, z]: Point, w: number, h: number, d: number) {
  for (let i = 0; i < 16; i++) {
    const plate = i % 2 ? 'galvanised' : 'steel'
    shapes.add(box(0.008, h * 0.95, d * (i % 2 ? 0.94 : 0.9)), plate, [
      x - w * 0.39 + (i * w * 0.78) / 15,
      y,
      z,
    ])
  }
  for (const side of [-1, 1]) {
    shapes.add(roundedBox(0.035, h, d, 0.012), 'blue', [x + (side * w) / 2, y, z])
  }
  for (const [a, b] of CORNERS) {
    const at: Point = [x, y + a * h * 0.44, z + b * d * 0.44]
    shapes.add(cylinder(0.012, w + 0.14, 10), 'steel', at, [0, 0, QUARTER])
    for (const side of [-1, 1]) {
      const nut: Point = [x + side * (w / 2 + 0.03), at[1], at[2]]
      shapes.add(cylinder(0.022, 0.02, 6), 'steel', nut, [0, 0, QUARTER])
    }
  }
}

/** A shut-off valve. `along` is the direction of the pipe it sits on. */
function ballValve(
  shapes: Shapes,
  [x, y, z]: Point,
  along: 'x' | 'y' | 'z',
  radius: number,
  handle: MaterialName = 'red',
) {
  const turned: Point =
    along === 'x' ? [0, 0, QUARTER] : along === 'z' ? [QUARTER, 0, 0] : [0, 0, 0]
  const body = radius * 1.6
  shapes.add(cylinder(body, radius * 2.6, 28), 'brass', [x, y, z], turned)
  for (const side of [-1, 1]) {
    const offset = side * radius * 1.5
    const at: Point =
      along === 'x' ? [x + offset, y, z] : along === 'z' ? [x, y, z + offset] : [x, y + offset, z]
    shapes.add(cylinder(body * 1.3, radius * 0.7, 6), 'brass', at, turned)
  }
  const lever = radius * 5
  if (along === 'y') {
    shapes.add(cylinder(radius * 0.3, body, 8), 'steel', [x, y, z + body * 1.3], [QUARTER, 0, 0])
    shapes.add(roundedBox(radius * 0.8, lever, 0.012, 0.005), handle, [
      x,
      y + lever * 0.35,
      z + body * 1.8,
    ])
  } else {
    shapes.add(cylinder(radius * 0.3, body, 8), 'steel', [x, y + body * 1.3, z])
    const size: Point = along === 'x' ? [lever, 0.012, radius * 0.8] : [radius * 0.8, 0.012, lever]
    const shift: Point = along === 'x' ? [lever * 0.35, 0, 0] : [0, 0, lever * 0.35]
    shapes.add(roundedBox(...size, 0.005), handle, [x + shift[0], y + body * 1.8, z + shift[2]])
  }
}

function motorValve(shapes: Shapes, [x, y, z]: Point) {
  shapes.add(roundedBox(0.2, 0.17, 0.17), 'brass', [x, y, z])
  shapes.add(cylinder(0.03, 0.14, 12), 'steel', [x, y, z + 0.13], [QUARTER, 0, 0])
  shapes.add(roundedBox(0.17, 0.21, 0.15, 0.03), 'casing', [x, y, z + 0.25])
  shapes.add(plane(0.1, 0.035), 'screen', [x, y + 0.03, z + 0.327])
}

function gauge(shapes: Shapes, [x, y, z]: Point) {
  shapes.add(cylinder(0.055, 0.03, 28), 'steel', [x, y, z], [QUARTER, 0, 0])
  shapes.add(cylinder(0.048, 0.004, 28), 'white', [x, y, z + 0.017], [QUARTER, 0, 0])
  shapes.add(box(0.004, 0.036, 0.002), 'red', [x + 0.009, y + 0.012, z + 0.021], [0, 0, -0.6])
  shapes.add(cylinder(0.01, 0.1, 10), 'brass', [x, y - 0.09, z])
}

/** A small pump that sits in a riser, with its electronics towards the viewer. */
function circulator(shapes: Shapes, [x, y, z]: Point, size: number, colour: MaterialName) {
  const s = (metres: number) => metres * size
  shapes.add(cylinder(s(0.13), s(0.17), 28), 'dark', [x, y, z], [QUARTER, 0, 0])
  shapes.add(torus(s(0.12), s(0.05)), colour, [x, y, z - s(0.02)])
  shapes.add(cylinder(s(0.11), s(0.24), 28), colour, [x, y, z + s(0.19)], [QUARTER, 0, 0])
  shapes.add(roundedBox(s(0.21), s(0.17), s(0.1), s(0.02)), 'dark', [x, y, z + s(0.33)])
  shapes.add(plane(s(0.12), s(0.06)), 'screen', [x, y + s(0.02), z + s(0.383)])
  shapes.add(sphere(s(0.011), 10), 'ledGreen', [x + s(0.07), y - s(0.045), z + s(0.383)])
}

/** A vessel with domed ends on four legs, standing on the floor. */
function standingTank(
  shapes: Shapes,
  [x, z]: readonly [number, number],
  radius: number,
  height: number,
  finish: MaterialName,
) {
  const legs = 0.2
  const straight = height - legs - radius * 0.7
  const middle = legs + radius * 0.35 + straight / 2
  shapes.add(cylinder(radius, straight, 48), finish, [x, middle, z])
  for (const side of [-1, 1]) {
    const dome = sphere(radius, 48).scale(1, 0.35, 1)
    shapes.add(dome, finish, [x, middle + (side * straight) / 2, z])
    shapes.add(
      torus(radius * 1.004, 0.011),
      'aluminium',
      [x, middle + side * straight * 0.47, z],
      [QUARTER, 0, 0],
    )
  }
  for (const [a, b] of CORNERS) {
    const at: Point = [x + a * radius * 0.6, legs / 2 + 0.03, z + b * radius * 0.6]
    shapes.add(cylinder(0.025, legs + 0.08, 12), 'black', at)
    shapes.add(cylinder(0.05, 0.012, 16), 'galvanised', [at[0], 0.006, at[2]])
  }
}

function controlCabinet(shapes: Shapes, [x, y, z]: Point, w: number, h: number) {
  shapes.add(roundedBox(w, h, 0.2), 'casing', [x, y, z])
  shapes.add(roundedBox(w * 0.56, h * 0.3, 0.02, 0.008), 'black', [x, y + h * 0.18, z + 0.105])
  shapes.add(plane(w * 0.5, h * 0.24), 'screen', [x, y + h * 0.18, z + 0.117])
  shapes.add(
    cylinder(0.02, 0.02, 16),
    'red',
    [x - w * 0.2, y - h * 0.18, z + 0.11],
    [QUARTER, 0, 0],
  )
  shapes.add(sphere(0.012, 10), 'ledGreen', [x + w * 0.2, y - h * 0.18, z + 0.108])
  shapes.add(box(0.012, h * 0.16, 0.02), 'black', [x + w * 0.44, y, z + 0.108])
}

function districtHeatingSubstation(shapes: Shapes) {
  const skid = shapes.at([-5.4, 0, -3.3])
  skid.add(box(4, 0.08, 1.1), 'frame', [0.1, 0.06, 0])
  for (const x of [-1.85, 0.1, 2.05]) skid.add(box(0.06, 1.95, 0.06), 'frame', [x, 1.02, -0.5])
  for (const y of [0.9, 1.55, 1.97]) skid.add(box(3.96, 0.05, 0.05), 'frame', [0.1, y, -0.5])
  plateHeatExchanger(skid, [-0.9, 0.95, 0], 0.42, 1.35, 0.5)
  motorValve(skid, [-1.62, 1.08, 0.35])
  ballValve(skid, [-1.62, 1.85, 0.35], 'y', 0.085)
  ballValve(skid, [-2.3, 2.05, -0.15], 'x', 0.085)
  circulator(skid, [0.55, 0.75, 0.05], 1.15, 'green')
  ballValve(skid, [0.55, 1.35, 0.05], 'y', 0.062, 'blue')
  gauge(skid, [-0.15, 1.05, 0.22])
  gauge(skid, [0.82, 1.9, 0.08])
  // Expansion vessel
  skid.add(capsule(0.27, 0.42), 'red', [1.6, 0.92, -0.14])
  skid.add(torus(0.271, 0.006), 'red', [1.6, 0.92, -0.14], [QUARTER, 0, 0])
  skid.add(cylinder(0.02, 0.3, 10), 'steel', [1.6, 0.34, -0.14])
  for (const angle of [0, 2.1, 4.2]) {
    const at: Point = [1.6 + Math.cos(angle) * 0.17, 0.28, -0.14 + Math.sin(angle) * 0.17]
    skid.add(cylinder(0.02, 0.42, 10), 'black', at)
  }
  controlCabinet(skid, [1.3, 1.68, -0.38], 0.6, 0.75)
}

function hotWaterPlant(shapes: Shapes) {
  plateHeatExchanger(shapes, [-2.5, 0.92, -3.25], 0.34, 1.1, 0.42)
  for (const [a, b] of CORNERS) {
    shapes.add(box(0.05, 0.4, 0.05), 'frame', [-2.5 + a * 0.16, 0.2, -3.25 + b * 0.16])
  }
  standingTank(shapes, [-1.2, -3.55], 0.44, 2.05, 'casing')
  standingTank(shapes, [-0.1, -3.55], 0.44, 2.05, 'casing')
  for (const x of [-1.2, -0.1]) {
    gauge(shapes, [x + 0.12, 1.42, -3.08])
    shapes.add(roundedBox(0.16, 0.1, 0.02, 0.006), 'dark', [x - 0.1, 1.05, -3.105])
  }
  circulator(shapes, [-1.2, 1.35, -2.5], 0.7, 'blue')
  ballValve(shapes, [-1.2, 2.1, -2.5], 'y', 0.03, 'blue')
  ballValve(shapes, [-0.1, 2.6, -2.7], 'y', 0.036)
  ballValve(shapes, [-1.86, 1.05, -2.8], 'y', 0.036, 'blue')
  // Water meter
  shapes.add(cylinder(0.08, 0.1, 28), 'brass', [-1.86, 1.6, -3.4])
  shapes.add(cylinder(0.075, 0.02, 28), 'white', [-1.86, 1.66, -3.4])
}

function heatingHeader(shapes: Shapes) {
  const start = 1.05
  const end = 4.2
  const centre = (start + end) / 2
  for (const [y, z] of [
    [1.15, -4.35],
    [0.7, -4],
  ] as const) {
    shapes.add(cylinder(0.12, end - start, 32), 'insulation', [centre, y, z], [0, 0, QUARTER])
    for (const x of [start, end]) {
      shapes.add(sphere(0.12, 28).scale(0.4, 1, 1), 'aluminium', [x, y, z])
    }
    for (const x of [start + 0.12, end - 0.12]) {
      shapes.add(box(0.05, y - 0.1, 0.05), 'frame', [x, (y - 0.1) / 2, z])
      shapes.add(box(0.16, 0.012, 0.16), 'frame', [x, 0.006, z])
    }
  }
  for (let i = 0; i < 6; i++) {
    const x = 1.32 + i * 0.5
    ballValve(shapes, [x, 1.42, -4.35], 'y', 0.036)
    circulator(shapes, [x, 1.75, -4.35], 0.62, 'green')
    ballValve(shapes, [x + 0.22, 1.15, -4], 'y', 0.036, 'blue')
    gauge(shapes, [x, 2.12, -4.28])
  }
}

function coolingPlant(shapes: Shapes) {
  standingTank(shapes, [5.6, -3.7], 0.55, 2.35, 'insulation')
  gauge(shapes, [5.45, 1.6, -3.12])
  shapes.add(roundedBox(0.22, 0.13, 0.02, 0.006), 'dark', [5.7, 1.3, -3.14])
  // Plinth with the two large pumps
  shapes.add(roundedBox(1.7, 0.14, 1.35, 0.02), 'concrete', [5.52, 0.07, -1.95])
  for (const x of [5.1, 5.95]) {
    shapes.add(box(0.34, 0.05, 0.95), 'frame', [x, 0.165, -1.9])
    shapes.add(cylinder(0.19, 0.16, 36), 'blue', [x, 0.52, -2.2], [QUARTER, 0, 0])
    shapes.add(torus(0.17, 0.06), 'blue', [x, 0.52, -2.2])
    shapes.add(cylinder(0.1, 0.1, 24), 'blue', [x, 0.7, -2.2])
    shapes.add(box(0.16, 0.24, 0.1), 'blue', [x, 0.3, -2.2])
    shapes.add(cylinder(0.035, 0.2, 16), 'steel', [x, 0.52, -2.05], [QUARTER, 0, 0])
    // Motor with cooling ribs
    shapes.add(cylinder(0.145, 0.42, 36), 'dark', [x, 0.52, -1.72], [QUARTER, 0, 0])
    for (let i = 0; i < 18; i++) {
      const angle = (i / 18) * Math.PI * 2
      const at: Point = [x + Math.cos(angle) * 0.15, 0.52 + Math.sin(angle) * 0.15, -1.72]
      shapes.add(box(0.03, 0.007, 0.36), 'dark', at, [0, 0, angle])
    }
    shapes.add(box(0.26, 0.16, 0.26), 'dark', [x, 0.3, -1.74])
    shapes.add(roundedBox(0.16, 0.1, 0.2), 'dark', [x, 0.71, -1.74])
    shapes.add(sphere(0.011, 10), 'ledGreen', [x + 0.05, 0.72, -1.638])
    // Open ring that guards the cooling fan
    shapes.add(torus(0.145, 0.014), 'dark', [x, 0.52, -1.4])
    for (const r of [0.05, 0.1]) shapes.add(torus(r, 0.003), 'steel', [x, 0.52, -1.385])
    for (const angle of [0, 1, 2, 3]) {
      shapes.add(box(0.28, 0.004, 0.004), 'steel', [x, 0.52, -1.388], [0, 0, (angle * Math.PI) / 4])
    }
  }
  ballValve(shapes, [5.1, 1.15, -2.2], 'y', 0.065, 'blue')
  ballValve(shapes, [5.95, 1.15, -2.2], 'y', 0.065, 'blue')
  // Headers along the right wall
  for (const [x, y] of [
    [7.4, 1.25],
    [7.1, 0.7],
  ] as const) {
    shapes.add(cylinder(0.12, 3.9, 32), 'insulation', [x, y, -0.55], [QUARTER, 0, 0])
    for (const z of [-2.5, 1.4]) {
      shapes.add(sphere(0.12, 28).scale(1, 1, 0.4), 'aluminium', [x, y, z])
    }
    for (const z of [-2.35, 1.25]) {
      shapes.add(box(0.05, y - 0.1, 0.05), 'frame', [x, (y - 0.1) / 2, z])
    }
  }
  for (let i = 0; i < 4; i++) {
    const z = -1.25 + i * 0.7
    ballValve(shapes, [7.4, 1.62, z], 'y', 0.04, 'blue')
    ballValve(shapes, [7.1, 1.2, z + 0.32], 'y', 0.04, 'blue')
  }
}

/** The fan of a pump motor, seen from the front. */
function motorFan(materials: Materials, at: Point): MovingPart {
  const blades = new Shapes()
  blades.add(cylinder(0.035, 0.03, 20), 'red', [0, 0, 0], [QUARTER, 0, 0])
  for (let i = 0; i < 5; i++) {
    const angle = (i / 5) * Math.PI * 2
    const middle: Point = [Math.cos(angle) * 0.075, Math.sin(angle) * 0.075, 0]
    blades.add(box(0.1, 0.045, 0.006), 'aluminium', middle, [0.5, 0, angle])
  }
  const object = blades.build(materials)
  object.position.set(...at)
  return { object, turn: (time) => (object.rotation.z = time * 9) }
}

/** The small wheel in the glass of the water meter. */
function meterWheel(materials: Materials, at: Point): MovingPart {
  const wheel = new Shapes()
  for (const angle of [0, Math.PI / 3, (2 * Math.PI) / 3]) {
    wheel.add(box(0.1, 0.004, 0.012), 'red', [0, 0, 0], [0, angle, 0])
  }
  const object = wheel.build(materials)
  object.position.set(...at)
  return { object, turn: (time) => (object.rotation.y = time * 2.5) }
}

export function createEquipment(materials: Materials): Equipment {
  const shapes = new Shapes()
  districtHeatingSubstation(shapes)
  hotWaterPlant(shapes)
  heatingHeader(shapes)
  coolingPlant(shapes)
  const group = new Group()
  const moving = [
    motorFan(materials, [5.1, 0.52, -1.43]),
    motorFan(materials, [5.95, 0.52, -1.43]),
    meterWheel(materials, [-1.86, 1.675, -3.4]),
  ]
  group.add(shapes.build(materials), ...moving.map((part) => part.object))
  return { group, moving }
}

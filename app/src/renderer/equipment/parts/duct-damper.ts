import { ExtrudeGeometry, Shape } from 'three/webgpu'
import { cylinder, Parts, roundedBox } from '../../scene/geometry'
import { addMoving, type MakePart } from './part'
import { ALONG_X, ALONG_Z, QUARTER, ring, turned } from './shapes'

/** From one end to the other, as in the 3D design, and the part in the middle, in metres. */
const [LENGTH, BODY] = [0.6, 0.36]
/** The sheet metal, and the rings where the ducts join. */
const [SHEET, RING] = [0.003, 0.018]
/** The box with the motor and the controller, on the back. */
const [BOX_WIDTH, BOX_HEIGHT, BOX_DEPTH] = [0.22, 0.2, 0.12]
/** How much of the front is cut open to show the blade, as an angle. */
const WINDOW = 1.9

/** The inside radius of a damper in metres, from its largest flow in l/s and the speed of that. */
export const damperRadius = (airFlow: number, velocity: number): number =>
  Math.sqrt(airFlow / 1000 / velocity / Math.PI)

/** Half the length of a damper: from its middle to each port. */
export const HALF = LENGTH / 2

/**
 * A round damper in a duct, with one blade that turns, the cross that measures the flow, and the box
 * of its motor. It is cut open at the front, so that the blade can be seen. `duct-diameter` is that
 * of the duct at both ends, in mm. Without it, the duct is as wide as the damper.
 */
export const makeDuctDamper: MakePart = ({ sizes }, materials) => {
  const { 'air-flow': airFlow = 100, velocity = 5, 'duct-diameter': duct } = sizes
  const radius = damperRadius(airFlow, velocity)
  const end = duct === undefined ? radius : duct / 2000

  // A building has many of these, and each material of each one is drawn by itself. So there are few.
  const still = new Parts()
  still.add('galvanised', cutTube(radius, BODY, WINDOW))
  // It gets narrower towards the blade, where the air must be fast enough to be measured.
  for (const side of [-1, 1]) {
    const cone = turned([
      [end, side * HALF],
      [end + SHEET, side * HALF],
      [radius + SHEET, (side * BODY) / 2],
      [radius, (side * BODY) / 2],
    ])
    still.add('galvanised', cone)
    still.add('galvanised', ring(end, end + RING, 0.012), [side * (HALF - 0.02), 0, 0])
    still.add('galvanised', ring(radius, radius + RING / 2, 0.012), [(side * BODY) / 2, 0, 0])
  }
  // Two thin tubes with holes across the air: the pressure in them tells how much passes.
  const cross = -BODY * 0.36
  still.add('brass', cylinder(0.004, 2 * radius, 10), [cross, 0, 0])
  still.add('brass', cylinder(0.004, 2 * radius, 10), [cross, 0, 0], ALONG_Z)

  const back = -radius - SHEET
  const box = [0.02, 0, back - 0.015 - BOX_DEPTH / 2] as const
  still.add('casing', roundedBox(BOX_WIDTH, BOX_HEIGHT, BOX_DEPTH, 0.02), box)
  still.add('galvanised', cylinder(0.024, 0.03, 20), [0.04, 0, back - 0.005], ALONG_Z)
  for (const y of [-0.03, 0.03]) {
    still.add('brass', cylinder(0.0035, 0.1, 8), [cross + 0.05, y, back - 0.03], ALONG_X)
  }

  const object = still.build(materials)
  const blade = new Parts()
  blade.add('aluminium', cylinder(radius * 0.97, 0.005, 48))
  blade.add('black', ring(radius * 0.95, radius * 0.985, 0.008), undefined, [0, 0, QUARTER])
  blade.add('aluminium', cylinder(0.007, 2 * radius + 0.02, 12), undefined, ALONG_Z)
  const turning = addMoving(object, 'blade', blade, materials, [0.04, 0, 0])

  let shown = 0
  const turn = (position: number) => {
    shown = position
    // Upright when it is shut, and along the air when it is open.
    turning.rotation.z = (1 - position) * QUARTER
  }
  turn(0)
  const outside = 2 * (Math.max(radius, end) + RING)
  return {
    object,
    extent: { length: LENGTH, height: outside, width: outside },
    longerBy: 0,
    ports: { inlet: [-HALF, 0, 0], outlet: [HALF, 0, 0] },
    show: ({ position }) => {
      turn(position)
    },
    get seen() {
      return `${String(Math.round(shown * 100))} % open`
    },
  }
}

/** A tube around x without the piece that faces the front. `open` is how wide that is, as an angle. */
function cutTube(radius: number, length: number, open: number) {
  // Seen along x, the front is on the left.
  const [from, to] = [Math.PI + open / 2, 3 * Math.PI - open / 2]
  const wall = new Shape()
    .absarc(0, 0, radius + SHEET, from, to, false)
    .absarc(0, 0, radius, to, from, true)
  return new ExtrudeGeometry(wall, { depth: length, bevelEnabled: false, curveSegments: 48 })
    .translate(0, 0, -length / 2)
    .rotateY(QUARTER)
}

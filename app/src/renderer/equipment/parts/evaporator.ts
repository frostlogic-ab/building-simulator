import { type InstancedMesh, Matrix4, Quaternion, Vector3 } from 'three/webgpu'
import { box, cylinder, Parts } from '../../scene/geometry'
import type { MakePart } from './part'
import { ALONG_X, bend, count } from './shapes'

/** From one fin to the next in the picture, and how thick one is. Real ones are ten times as close. */
const [PITCH, FIN] = [0.052, 0.004]
const TUBE = 0.009
const [ROW, TUBES_APART] = [0.075, 0.09]
/** What the frost reaches out over the edge of a fin when it fills all the room, in metres. */
const OVER_EDGE = 0.035
/** When it takes this share of the room, frost lies on all of each fin. */
const ALL_OVER = 0.01

/** How the frost on a fin looks. */
export interface FrostLook {
  /** On both sides of the fin together, in metres in the picture. */
  thickness: number
  /** The share of the fin that is white, from where the cold refrigerant enters. */
  reach: number
}

/**
 * How frost looks that takes this share of the room between the fins, as the core has calculated it
 * from its mass. On a usual day that is a layer thinner than paper, so the picture shows its root:
 * four times the mass is twice as thick. More frost is always thicker, and none is nothing.
 */
export function lookOfFrost(filled: number): FrostLook {
  const share = Math.min(1, Math.max(0, filled))
  return {
    thickness: (PITCH - FIN) * Math.sqrt(share),
    reach: Math.min(1, Math.sqrt(share / ALL_OVER)),
  }
}

/**
 * Tubes along the width with fins across them, where refrigerant boils and cools the air. White frost
 * lies on each fin. It gets thicker with the mass of the frost, until none of the air gets through.
 */
export const makeEvaporator: MakePart = ({ room }, materials) => {
  const { length, height, width } = room
  const fins = Math.max(2, Math.floor((length - 0.06) / PITCH))
  const still = new Parts()
  for (const side of [-1, 1]) {
    still.add('galvanised', box(0.006, height, width), [side * (length / 2 - 0.012), 0, 0])
  }
  const places = count(fins).map((i) => (i - (fins - 1) / 2) * PITCH)
  const fin = box(FIN, height * 0.94, width * 0.94)
  for (const x of places) still.add('aluminium', fin, [x, 0, 0])

  const rows = Math.max(1, Math.floor(width / ROW))
  const tubes = Math.max(2, Math.floor((height * 0.9) / TUBES_APART / 2) * 2)
  const y = (i: number) => (i - (tubes - 1) / 2) * TUBES_APART
  const joint = bend(TUBES_APART / 2, TUBE).rotateY(Math.PI / 2)
  for (const row of count(rows)) {
    const z = (row - (rows - 1) / 2) * ROW
    for (const i of count(tubes)) {
      still.add('copper', cylinder(TUBE, length, 10), [0, y(i), z], ALONG_X)
      if (i % 2 === 0) still.add('copper', joint, [length / 2, y(i) + TUBES_APART / 2, z])
    }
  }
  const object = still.build(materials)

  // One box of frost around each fin. Only its size changes, so it costs nothing to show. Its foot is
  // at zero, so that it grows upwards from there.
  const lump = box(1, height * 0.94, width * 0.94).translate(0, (height * 0.94) / 2, 0)
  const all = places.map(() => new Matrix4())
  const frost = new Parts().add('frost', lump).repeat(materials, all).at(0) as
    InstancedMesh | undefined
  if (!frost) throw new Error('The frost has a shape')
  frost.castShadow = false
  frost.frustumCulled = false
  object.add(frost)

  const [at, turn, size, place] = [new Vector3(), new Quaternion(), new Vector3(), new Matrix4()]
  const foot = (-height * 0.94) / 2
  let shown = -1
  const cover = (filled: number) => {
    if (filled === shown) return
    shown = filled
    const { thickness, reach } = lookOfFrost(filled)
    const out = 1 + (OVER_EDGE * filled) / Math.min(height, width)
    places.forEach((x, i) => {
      // Not every fin has the same: the frost is a little rough.
      const rough = 1 + 0.12 * Math.sin(i * 12.9) * (1 - filled)
      size.set(FIN + thickness * rough, Math.min(1, reach * rough) * out, out)
      frost.setMatrixAt(i, place.compose(at.set(x, foot, 0), turn, size))
    })
    frost.instanceMatrix.needsUpdate = true
    frost.visible = filled > 0
  }
  cover(0)
  return {
    object,
    extent: room,
    longerBy: 0,
    ports: {
      inlet: [-length / 2, y(0), 0],
      outlet: [length / 2, y(tubes - 1), 0],
    },
    show: ({ frost: filled = 0 }) => {
      cover(filled)
    },
    get seen() {
      return shown > 0 ? `with frost in ${(shown * 100).toFixed(2)} % of its gaps` : 'without frost'
    },
  }
}

import { type BufferGeometry, Group, InstancedMesh } from 'three/webgpu'
import { box, cylinder, Parts, roundedBox } from '../../scene/geometry'
import { keepApart } from '../../scene/paint'
import { type MakePart, openness } from './part'
import { ALONG_Z, count, QUARTER, slab } from './shapes'

const LENGTH = 0.13

/** Blades that turn to let air through. Each one turns the other way than the one next to it. */
export const makeDamper: MakePart = ({ room }, materials) => {
  const still = new Parts()
  const blades = Math.max(2, Math.round((room.height - 0.05) / 0.1))
  const pitch = (room.height - 0.05) / blades
  // The blades are as wide as they are apart, and may be too wide for the usual length.
  const length = Math.max(LENGTH, pitch + 0.02)
  const wide = room.width - 0.13
  const middle = -0.035
  const front = middle + wide / 2

  for (const side of [-1, 1]) {
    const y = side * (room.height / 2 - 0.0125)
    still.add('aluminium', box(length, 0.025, room.width), [0, y, 0])
    still.add('aluminium', box(length, room.height, 0.02), [
      0,
      0,
      middle + side * (wide / 2 + 0.01),
    ])
  }

  const object = still.build(materials)
  const shape = bladeShape(pitch * 1.03, wide - 0.004)
  const parts = new Parts()
  parts.add('aluminium', shape)
  parts.add('steel', cylinder(0.006, wide + 0.06, 12), undefined, ALONG_Z)
  // The gear that joins it to the next blade
  parts.add('dark', cylinder(pitch * 0.42, 0.01, 28), [0, 0, wide / 2 + 0.03], ALONG_Z)
  parts.add('steel', box(pitch * 0.6, 0.008, 0.006), [0, 0, wide / 2 + 0.037])
  const turning = count(blades).map((i) => {
    const blade = new Group()
    blade.name = `blade-${String(i + 1)}`
    blade.position.set(0, (i - (blades - 1) / 2) * pitch, middle)
    return blade
  })
  // All blades are drawn in one go, because each mesh costs time in every frame. They share their places.
  const drawn = new Group()
  drawn.name = 'blades'
  drawn.add(
    ...parts.repeat(
      materials,
      turning.map(({ matrix }) => matrix),
    ),
  )
  for (const mesh of drawn.children) mesh.castShadow = false
  keepApart(drawn)
  object.add(drawn, ...turning)

  // The motor on the shaft of one blade
  const motor = new Parts()
  const driven = (Math.floor(blades / 2) - (blades - 1) / 2) * pitch
  motor.add('casing', roundedBox(0.075, 0.13, 0.035, 0.01), [0, driven - 0.02, front + 0.062])
  motor.add('dark', cylinder(0.018, 0.01, 20), [0, driven, front + 0.083], ALONG_Z)
  object.add(motor.build(materials))

  let shown = -1
  const turn = (position: number) => {
    if (position === shown) return
    shown = position
    turning.forEach((blade, i) => {
      blade.rotation.z = (i % 2 === 0 ? 1 : -1) * position * QUARTER
      blade.updateMatrix()
    })
    // `mergePaint` may have made one mesh of several.
    for (const mesh of drawn.children) {
      if (!(mesh instanceof InstancedMesh)) continue
      turning.forEach(({ matrix }, i) => {
        mesh.setMatrixAt(i, matrix)
      })
      mesh.instanceMatrix.needsUpdate = true
    }
  }
  turn(0)
  return {
    object,
    extent: { length, height: room.height, width: room.width },
    longerBy: length - LENGTH,
    ports: {},
    show: ({ position }) => {
      turn(position)
    },
    get seen() {
      return openness(shown)
    },
  }
}

/** A blade that is thick in the middle and thin at its edges. It stands upright when closed. */
function bladeShape(high: number, wide: number): BufferGeometry {
  const steps = 8
  const side = (towards: 1 | -1) =>
    count(steps + 1).map((i): [number, number] => {
      const t = i / steps
      return [towards * (0.0015 + 0.007 * Math.sin(Math.PI * t)), (t - 0.5) * high]
    })
  return slab([...side(1), ...side(-1).reverse()], wide)
}

import {
  BoxGeometry,
  type BufferGeometry,
  ConeGeometry,
  Euler,
  type Group,
  InstancedBufferAttribute,
  InstancedMesh,
  Matrix4,
  Quaternion,
  Vector3,
} from 'three/webgpu'
import type { Materials } from '../scene/materials'
import type { Point } from '../scene/geometry'
import { randomFrom } from './random'

const HOUSES = 215
/** The nearest and the furthest houses, in metres from the building. */
const [NEAREST, FURTHEST] = [85, 240]
/** Their walls go down into the haze, so that no foot is seen. */
const DOWN = 14
/** The random number of a roof without windows. */
const NO_WINDOWS = -0.5

interface House {
  at: Point
  /** Radians around y. */
  turn: number
  size: Point
  seed: number
}

/** Churches with a tower and a nave: the direction from the building in radians, and the height. */
const CHURCHES = [
  { angle: -1.85, away: 192, height: 17, spire: 17 },
  { angle: -2.14, away: 178, height: 13, spire: 11 },
  { angle: -1.11, away: 198, height: 20, spire: 21 },
  { angle: -0.53, away: 191, height: 14, spire: 13 },
  { angle: 3.48, away: 180, height: 15, spire: 14 },
  { angle: 0.75, away: 177, height: 14, spire: 12 },
  { angle: 2.17, away: 194, height: 16, spire: 15 },
] as const

/** The houses around the building at `middle`, which reaches `reach` metres from there. */
export function createCity(middle: Point, reach: number, materials: Materials): Group['children'] {
  const random = randomFrom(11)
  const further = Math.max(0, reach - 40)
  const houses: House[] = []
  const spires: House[] = []
  const put = (angle: number, away: number, size: Point, turn: number) => {
    const at: Point = [Math.cos(angle) * away, -DOWN, Math.sin(angle) * away]
    houses.push({ at, turn, size: [size[0], size[1] + DOWN, size[2]], seed: random() })
  }
  for (let i = 0; i < HOUSES; i++) {
    const angle = random(0, 2 * Math.PI)
    const away = random(NEAREST, FURTHEST)
    // The ones further away are higher, or nobody would see them behind the others.
    const height = random(3, 13) + (away - NEAREST) * 0.035
    const size: Point = [random(9, 26), height, random(9, 16)]
    put(angle, away + further, size, -angle + Math.PI / 2 + random(-0.2, 0.2))
  }
  for (const { angle, away, height, spire } of CHURCHES) {
    const turn = -angle + Math.PI / 2
    const [tower, nave] = [height * 0.32, height * 0.5]
    put(angle, away + further, [tower, height, tower], turn)
    put(angle + 0.07, away + further + 3, [22, nave, 10], turn)
    const top = (along: number, more: number, y: number): Point => [
      Math.cos(along) * (away + further + more),
      y,
      Math.sin(along) * (away + further + more),
    ]
    spires.push(
      { at: top(angle, 0, height), turn, size: [tower, spire, tower], seed: NO_WINDOWS },
      { at: top(angle + 0.07, 3, nave), turn, size: [22, 7, 10], seed: NO_WINDOWS },
    )
  }
  const cube = new BoxGeometry(1, 1, 1).translate(0, 0.5, 0)
  const cone = new ConeGeometry(Math.SQRT1_2, 1, 4).rotateY(Math.PI / 4).translate(0, 0.5, 0)
  return [
    [cube, houses],
    [cone, spires],
  ].map(([shape, all]) => {
    const mesh = repeat(shape as BufferGeometry, all as House[], materials)
    mesh.position.set(...middle)
    return mesh
  })
}

function repeat(shape: BufferGeometry, houses: readonly House[], materials: Materials) {
  const data = houses.flatMap(({ size, seed }) => [...size, seed])
  shape.setAttribute('house', new InstancedBufferAttribute(new Float32Array(data), 4))
  const mesh = new InstancedMesh(shape, materials.city, houses.length)
  houses.forEach(({ at, turn, size }, i) => {
    const place = new Matrix4().compose(
      new Vector3(...at),
      new Quaternion().setFromEuler(new Euler(0, turn, 0)),
      new Vector3(...size),
    )
    mesh.setMatrixAt(i, place)
  })
  mesh.name = 'city'
  // It is on all sides, and its shader moves what is in the way.
  mesh.frustumCulled = false
  return mesh
}

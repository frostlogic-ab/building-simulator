import {
  Box3,
  BufferGeometry,
  Float32BufferAttribute,
  Group,
  type Object3D,
  SpotLight,
  Vector3,
} from 'three/webgpu'
import { SHADOW_ONLY } from './fade'
import { box, cylinder, duct, Parts, pipe, type Point, roundedBox, sphere } from './geometry'
import type { Materials } from './materials'
import type { Content } from './stage'

/** The inside of the room. */
const ROOM = { west: -3.6, east: 3.6, north: -2.4, south: 2.4, height: 2.9 }
const WALL = 0.36
const SLAB = 0.3
/** The ground is cut open along the front of the building. */
const CUT = ROOM.south + WALL - 0.04
const LAMPS = [-1.8, 1.8]

export interface TestScene extends Content {
  /** The wall on the open side. */
  front: Object3D
  /** The other walls, the roof and the floor. */
  shell: Object3D
}

/**
 * One furnished room in the snow, with something of everything the stage can do. The app shows it
 * until it can show the building itself.
 */
export function createTestScene(materials: Materials): TestScene {
  const front = new Parts()
  wall(front, 'south', [
    [-3.1, -0.2],
    [0.3, 3.1],
  ])
  const shell = new Parts()
  wall(shell, 'north', [[-0.6, 2.8]])
  addEndsAndRoof(shell)

  const inside = new Parts()
  addFloor(inside)
  furnish(inside)
  addTechnology(inside)

  const object = new Group()
  const groups = {
    front: front.build(materials),
    shell: shell.build(materials),
    inside: inside.build(materials),
    outside: createGround().build(materials),
  }
  object.add(...Object.values(groups), ...createLamps())
  return {
    object,
    front: groups.front,
    shell: groups.shell,
    bounds: new Box3(new Vector3(-4.4, -1, -3), new Vector3(4.4, 3.6, 3)),
    room: new Box3(
      new Vector3(ROOM.west, 0, ROOM.north),
      new Vector3(ROOM.east, ROOM.height, ROOM.south),
    ),
  }
}

const WINDOW = { sill: 0.75, head: 2.45 }

/** A long wall of brick with plaster on the inside, and windows from west to east. */
function wall(parts: Parts, side: 'north' | 'south', windows: readonly [number, number][]): void {
  const outwards = side === 'south' ? 1 : -1
  const inner = side === 'south' ? ROOM.south : ROOM.north
  const piece = (from: number, to: number, low: number, high: number) => {
    const middle = [(from + to) / 2, (low + high) / 2] as const
    const [w, h] = [to - from, high - low]
    // The plaster ends where the room does, and the brick goes on to the corner.
    const [start, end] = [Math.max(from, ROOM.west), Math.min(to, ROOM.east)]
    parts.add('wall', box(end - start, h, 0.04), [
      (start + end) / 2,
      middle[1],
      inner + outwards * 0.02,
    ])
    for (const [corner, reach] of [
      [from, start],
      [end, to],
    ] as const) {
      const at = [(corner + reach) / 2, middle[1], inner + outwards * 0.02] as const
      if (reach > corner) parts.add('brick', box(reach - corner, h, 0.04), at)
    }
    const brick = box(w, h, WALL - 0.04)
    parts.add('brick', brick, [...middle, inner + outwards * (WALL / 2 + 0.02)])
  }
  const [west, east] = [ROOM.west - WALL, ROOM.east + WALL]
  piece(west, east, 0, WINDOW.sill)
  piece(west, east, WINDOW.head, ROOM.height)
  let from = west
  for (const [start, end] of windows) {
    piece(from, start, WINDOW.sill, WINDOW.head)
    addWindow(parts, start, end, inner + (outwards * WALL) / 2)
    from = end
  }
  piece(from, east, WINDOW.sill, WINDOW.head)
}

function addWindow(parts: Parts, west: number, east: number, z: number): void {
  const [x, y] = [(west + east) / 2, (WINDOW.sill + WINDOW.head) / 2]
  const [w, h] = [east - west, WINDOW.head - WINDOW.sill]
  for (const edge of [WINDOW.sill + 0.03, WINDOW.head - 0.03]) {
    parts.add('frame', box(w, 0.06, 0.09), [x, edge, z])
  }
  for (const edge of [west + 0.03, x, east - 0.03]) {
    parts.add('frame', box(0.06, h, 0.09), [edge, y, z])
  }
  parts.add('glass', box(w, h, 0.02), [x, y, z])
}

function addEndsAndRoof(parts: Parts): void {
  const depth = ROOM.south - ROOM.north
  const [w, d] = [ROOM.east - ROOM.west + 2 * WALL, depth + 2 * WALL]
  const middle = ROOM.height / 2
  for (const side of [-1, 1]) {
    const x = side * (ROOM.east + WALL / 2)
    parts.add('brick', box(WALL, ROOM.height, depth), [x, middle, 0])
    parts.add('cut', box(WALL, ROOM.height, 0.02), [x, middle, ROOM.south + 0.01])
  }
  parts.add('plank', box(0.03, ROOM.height, depth), [ROOM.west + 0.015, middle, 0])
  parts.add('wall', box(0.03, ROOM.height, depth), [ROOM.east - 0.015, middle, 0])

  parts.add('concrete', box(w, SLAB, d), [0, ROOM.height + SLAB / 2, 0])
  parts.add('snow', box(w - 0.3, 0.12, d - 0.3), [0, ROOM.height + SLAB + 0.06, 0])
}

function addFloor(parts: Parts): void {
  const [w, d] = [ROOM.east - ROOM.west, ROOM.south - ROOM.north]
  parts.add('cut', box(w + 2 * WALL, SLAB, d + 2 * WALL), [0, -SLAB / 2 - 0.01, 0])
  parts.add('oak', box(w, 0.02, d), [0, -0.01, 0])
}

function furnish(parts: Parts): void {
  const sofa: Point = [-1.5, 0, 0.9]
  const at = (x: number, y: number, z: number): Point => [sofa[0] + x, y, sofa[2] + z]
  parts.add('rust', roundedBox(1.9, 0.26, 0.8, 0.07), at(0, 0.3, 0))
  parts.add('rust', roundedBox(1.9, 0.46, 0.2, 0.07), at(0, 0.58, -0.36))
  for (const side of [-1, 1]) {
    parts.add('rust', roundedBox(0.18, 0.42, 0.82, 0.07), at(side * 0.95, 0.4, 0))
    parts.add('black', cylinder(0.02, 0.18, 12), at(side * 0.8, 0.09, 0.28))
    parts.add('black', cylinder(0.02, 0.18, 12), at(side * 0.8, 0.09, -0.28))
  }

  parts.add('white', cylinder(0.42, 0.03, 48), [0.25, 0.72, 0.9])
  parts.add('black', cylinder(0.03, 0.7), [0.25, 0.36, 0.9])
  parts.add('black', cylinder(0.24, 0.02, 32), [0.25, 0.01, 0.9])

  // A desk with a screen
  parts.add('plank', roundedBox(1.6, 0.04, 0.75, 0.01), [2.3, 0.73, -0.6])
  for (const x of [1.6, 3]) {
    for (const z of [-0.9, -0.3]) parts.add('white', cylinder(0.025, 0.71, 12), [x, 0.355, z])
  }
  parts.add('black', roundedBox(0.62, 0.38, 0.03, 0.01), [2.3, 1.08, -0.75])
  parts.add('screen', box(0.58, 0.34, 0.004), [2.3, 1.08, -0.732])
  parts.add('black', cylinder(0.02, 0.2, 12), [2.3, 0.85, -0.77])

  const plant: Point = [-3.1, 0, 1.75]
  parts.add('white', cylinder(0.16, 0.36, 32, 0.21), [plant[0], 0.18, plant[2]])
  for (let i = 0; i < 26; i++) {
    const turn = i * 2.4
    const lean = 0.35 + (i % 5) * 0.17
    const height = 0.5 + (i / 26) * 0.75
    const away = Math.sin(lean) * 0.22
    const leaf = sphere(0.21, 10).scale(0.3, 1, 0.1)
    parts.add(
      'leaf',
      leaf.rotateX(lean),
      [plant[0] + Math.sin(turn) * away, height, plant[2] + Math.cos(turn) * away],
      [0, turn, 0],
    )
  }
}

/** A radiator with its pipes, and an air duct that leaves through the roof. */
function addTechnology(parts: Parts): void {
  for (let i = 0; i < 18; i++) {
    parts.add('white', roundedBox(0.075, 0.5, 0.09, 0.015), [0.4 + i * 0.085, 0.42, -2.28])
  }
  for (const [y, z] of [
    [0.22, -2.29],
    [0.62, -2.26],
  ] as const) {
    const route: Point[] = [
      [0.4, y, z],
      [0.1 - y * 0.3, y, z],
      [0.1 - y * 0.3, 0.1 + y * 0.12, z],
      [-3.45, 0.1 + y * 0.12, z],
      [-3.45, ROOM.height, z],
    ]
    parts.add('copper', pipe(route, 0.013, 0.06))
  }
  parts.add('brass', cylinder(0.024, 0.07), [0.3, 0.62, -2.26], [0, 0, Math.PI / 2])

  parts.add(
    'galvanised',
    duct(
      [
        [3.3, 2.58, -1.5],
        [0.2, 2.58, -1.5],
        [0.2, 2.58, 0.2],
        [-2.7, 2.58, 0.2],
        [-2.7, 2.58, -1.5],
        [-2.7, 4.1, -1.5],
      ],
      0.4,
      0.2,
      0.35,
    ),
  )
  parts.add('white', cylinder(0.14, 0.12, 32, 0.09), [2.2, 2.42, -1.5])
  parts.add('white', cylinder(0.14, 0.12, 32, 0.09), [-1.2, 2.42, 0.2])
  parts.add('galvanised', roundedBox(0.6, 0.08, 0.6), [-2.7, 4.16, -1.5])

  for (const x of LAMPS) {
    parts.add('white', roundedBox(1.5, 0.06, 0.16), [x, 2.42, 1.1])
    parts.add('lamp', box(1.4, 0.012, 0.11), [x, 2.386, 1.1])
    for (const side of [-0.6, 0.6]) {
      parts.add('black', cylinder(0.004, 0.45, 6), [x + side, 2.67, 1.1])
    }
  }
}

function createLamps(): Object3D[] {
  return LAMPS.flatMap((x) => {
    const lamp = new SpotLight(0xffd6a6, 24, 0, 1.42, 1, 2)
    lamp.position.set(x, 2.36, 1.1)
    lamp.target.position.set(x, 0, 0.6)
    lamp.castShadow = true
    lamp.shadow.mapSize.set(1024, 1024)
    lamp.shadow.camera.near = 0.05
    lamp.shadow.camera.far = 8
    lamp.shadow.camera.layers.enable(SHADOW_ONLY)
    lamp.shadow.bias = -0.0006
    lamp.shadow.normalBias = 0.02
    lamp.shadow.radius = 4
    // Nothing in the room moves.
    lamp.shadow.autoUpdate = false
    lamp.shadow.needsUpdate = true
    return [lamp, lamp.target]
  })
}

const groundHeight = (x: number, z: number): number => {
  const far = Math.max(0, Math.hypot(x / 1.4, z) - 4.5)
  return (
    -0.12 + Math.min(1, far / 6) * (0.18 * Math.sin(x * 0.55) + 0.14 * Math.sin(z * 0.7 + x * 0.2))
  )
}

/** Snow, and below it the layers of a Stockholm building pit, cut open along the front. */
function createGround(): Parts {
  const parts = new Parts()
  parts.add(
    'snow',
    grid(90, 60, (u, v) => {
      const x = (u - 0.5) * 240
      const z = CUT - v * v * 160
      return [x, groundHeight(x, z), z]
    }),
  )
  const top = (x: number) => groundHeight(x, CUT)
  const layers = [
    { name: 'snow', low: (x: number) => top(x) - 0.16 },
    { name: 'soil', low: (x: number) => top(x) - 1.3 + 0.16 * Math.sin(x * 0.8) },
    { name: 'rock', low: () => -30 },
  ] as const
  let above = top
  for (const { name, low } of layers) {
    const high = above
    parts.add(
      name,
      grid(400, 1, (u, v) => {
        const x = (u - 0.5) * 240
        return [x, low(x) + (high(x) - low(x)) * v, CUT]
      }),
    )
    above = low
  }

  for (const [x, z, size] of [
    [-6.6, -3.2, 1],
    [-9.2, -6.5, 1.25],
    [6.9, -4.4, 1.15],
    [9.8, -2.2, 0.9],
    [12.5, -9, 1.4],
    [-13.5, -11, 1.3],
    [2.5, -13, 1.35],
    [-3.5, -16, 1.2],
  ] as const) {
    addSpruce(parts, [x, groundHeight(x, z), z], size)
  }
  return parts
}

function addSpruce(parts: Parts, [x, y, z]: Point, size: number): void {
  parts.add('dark', cylinder(0.09 * size, 0.8 * size, 10), [x, y + 0.4 * size, z])
  const layers = 11
  for (let i = 0; i < layers; i++) {
    const radius = (1 - i / layers) ** 0.85 * 1.35 * size + 0.1
    const height = 0.95 * size
    const at: Point = [x, y + (0.85 + i * 0.4) * size, z]
    const turn = i * 1.7 + x
    parts.add('spruce', branches(radius, height, turn), at)
    // The snow that lies on the branches, not on all of them.
    parts.add('snow', branches(radius * 0.86, height * 0.9, turn + 0.13, 0.5), [x, at[1] + 0.07, z])
  }
}

/** A cone with a ragged edge. With `gaps`, that share of it reaches less far. */
function branches(radius: number, height: number, turn: number, gaps = 0): BufferGeometry {
  const cone = cylinder(radius, height, 34, 0)
  const position = cone.getAttribute('position')
  for (let i = 0; i < position.count; i++) {
    if (position.getY(i) > 0) continue
    const angle = Math.atan2(position.getZ(i), position.getX(i))
    const spike = 0.5 + 0.5 * Math.sin(Math.round((angle * 17) / Math.PI) * 2.6 + turn * 5)
    const bare = Math.sin(angle * 3 + turn * 4) < gaps * 2 - 1 ? 1 - gaps : 1
    const reach = (0.66 + 0.34 * spike) * bare
    position.setX(i, position.getX(i) * reach)
    position.setZ(i, position.getZ(i) * reach)
    position.setY(i, position.getY(i) * reach - 0.12 * spike * radius)
  }
  cone.computeVertexNormals()
  return cone
}

/** A surface of `columns` by `rows` pieces. `at` gives its shape for `u` and `v` from 0 to 1. */
function grid(columns: number, rows: number, at: (u: number, v: number) => Point): BufferGeometry {
  const positions: number[] = []
  const indices: number[] = []
  for (let row = 0; row <= rows; row++) {
    for (let column = 0; column <= columns; column++) {
      positions.push(...at(column / columns, row / rows))
      if (row === rows || column === columns) continue
      const a = row * (columns + 1) + column
      const b = a + columns + 1
      indices.push(a, a + 1, b, b, a + 1, b + 1)
    }
  }
  const count = positions.length / 3
  const geometry = new BufferGeometry()
    .setAttribute('position', new Float32BufferAttribute(positions, 3))
    .setAttribute('uv', new Float32BufferAttribute(new Float32Array(count * 2), 2))
    .setIndex(indices)
  geometry.computeVertexNormals()
  return geometry
}

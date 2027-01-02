import {
  Box3,
  BoxGeometry,
  BufferAttribute,
  BufferGeometry,
  Color,
  CylinderGeometry,
  Euler,
  Group,
  IcosahedronGeometry,
  InstancedBufferAttribute,
  InstancedMesh,
  LatheGeometry,
  Matrix4,
  type NodeMaterial,
  Quaternion,
  SphereGeometry,
  Vector2,
  Vector3,
} from 'three/webgpu'
import type { Point } from '../scene/geometry'
import type { Materials } from '../scene/materials'

/** What a package looks like. Each shape is one metre wide, high and deep, and stands on the ground. */
export type PackageShape = 'box' | 'can' | 'bottle' | 'bag' | 'ball'

/** Something that is sold: how wide and high it is, and its colours. All of them are our own. */
export interface Product {
  readonly shape: PackageShape
  readonly width: number
  readonly height: number
  readonly colours: readonly string[]
}

const product = (
  shape: PackageShape,
  width: number,
  height: number,
  ...colours: readonly string[]
): Product => ({ shape, width, height, colours })

/** What stands on the shelves, by department. From the 3D design. */
export const PRODUCTS = {
  drink: [
    product(
      'bottle',
      0.085,
      0.27,
      '#c9402f',
      '#e07a26',
      '#3f8f56',
      '#e9c33c',
      '#d9e8ee',
      '#5a2f24',
    ),
    product('bottle', 0.07, 0.23, '#b8dbe8', '#d5efe4', '#f1a63c'),
    product('can', 0.066, 0.12, '#c23a32', '#2f6fa8', '#d9dcdd', '#4a9a5a', '#e8a23a'),
  ],
  /** What is in the cabinets for milk, meat, vegetables and frozen goods. */
  dairy: [
    product('box', 0.075, 0.2, '#f3f6f7', '#dfeaf4', '#e5efe2'),
    product('box', 0.075, 0.2, '#3c7fc0', '#4aa05a', '#e2b43a', '#d2503c'),
    product('can', 0.09, 0.1, '#f2efe6', '#e9c9d4', '#f0d58c'),
    product('box', 0.13, 0.07, '#f0d060', '#e9e2cf', '#c9d8e6'),
    product('bottle', 0.08, 0.21, '#f7f4ea', '#eddcc0', '#e3b7bf'),
  ],
  meat: [
    product('box', 0.19, 0.05, '#a63a34', '#c35a4c', '#b04a3e'),
    product('box', 0.17, 0.045, '#d98a7a', '#e2a493', '#e5b8a4'),
    product('box', 0.15, 0.06, '#22262a', '#e8e4da', '#7c2620'),
    product('box', 0.12, 0.09, '#f1e6d2', '#c8b48c', '#d9d9d4'),
  ],
  fish: [
    product('box', 0.19, 0.045, '#ef8a63', '#f3a27e', '#cfd6d8'),
    product('box', 0.16, 0.05, '#2c5f96', '#dfeaf4', '#8fb4c4'),
    product('can', 0.1, 0.07, '#e8ecec', '#3a6ea8', '#c9d8e6'),
  ],
  fresh: [
    product('bag', 0.17, 0.14, '#5f9a3f', '#79b24a', '#4a8540'),
    product('box', 0.16, 0.09, '#c8372d', '#7a2b58', '#d95a2a', '#4c7f3a'),
    product('box', 0.13, 0.1, '#f0ead8', '#7fae50', '#e0b13f'),
  ],
  frozen: [
    product('bag', 0.2, 0.22, '#3f8a4f', '#2e6fa6', '#d9e6ee', '#c9563e'),
    product('box', 0.24, 0.05, '#c4432f', '#e6dcc6', '#2f7a5a', '#e2a336'),
    product('box', 0.16, 0.12, '#eef2f4', '#3a6ea8', '#b14a6a', '#e7c35a'),
  ],
  dry: [
    product('box', 0.15, 0.24, '#d9a441', '#c4502f', '#3f7f5a', '#2f5f8f', '#e9e1cd'),
    product('box', 0.11, 0.17, '#a8452e', '#e6d2a2', '#5b7f9a', '#8a5a34', '#dadfd6'),
    product('can', 0.075, 0.11, '#c23f2e', '#d8c28a', '#5a8a4a', '#d9dcdc'),
    product('bottle', 0.075, 0.24, '#6a2f22', '#b98a2c', '#4a6b34', '#d8b45a'),
    product('bag', 0.17, 0.22, '#e6c25a', '#b9572f', '#7c4a2c', '#3b7a86', '#e9e3d6'),
    product('can', 0.09, 0.14, '#e8ddc6', '#b98f5a', '#9a4a30'),
  ],
  house: [
    product('box', 0.2, 0.26, '#3f7fae', '#6aa8c4', '#e8eef0', '#7fae8a'),
    product('bottle', 0.09, 0.26, '#3a86b8', '#e3c23f', '#d9e6ea', '#66a877', '#d07a9a'),
    product('box', 0.26, 0.2, '#eef1f0', '#d9e3e8'),
  ],
  /** Boxes as they come from the lorry. */
  stored: [
    product('box', 0.4, 0.28, '#b98f63', '#c9a578', '#e2dccd', '#6f9a56'),
    product('box', 0.32, 0.2, '#3f7f5a', '#c9d3d8', '#a64a36'),
    product('box', 0.38, 0.26, '#b98f63', '#5b86ac', '#d5dde2'),
  ],
} as const satisfies Record<string, readonly Product[]>

/** Loaves and buns. */
export const BREAD = ['#b9702f', '#8f4f22', '#cf9450', '#a35d2a', '#d9ab6a'] as const

/** Fruit and vegetables: their colour, and how far it is from their middle to their edge. */
export const FRUIT: readonly (readonly [colour: string, radius: number])[] = [
  ['#cf2f25', 0.075],
  ['#7fb23a', 0.078],
  ['#ef8a1f', 0.08],
  ['#f2c62e', 0.075],
  ['#d9361f', 0.06],
  ['#3f7d33', 0.09],
  ['#7a2f63', 0.055],
  ['#e9b04a', 0.085],
  ['#e8622a', 0.07],
  ['#a8c64a', 0.085],
  ['#5a8f35', 0.1],
  ['#b8452e', 0.07],
]

const onGround = (shape: BufferGeometry): BufferGeometry => shape.translate(0, 0.5, 0)

const PROFILE = [
  [0, 0],
  [0.5, 0],
  [0.5, 0.58],
  [0.42, 0.68],
  [0.19, 0.8],
  [0.17, 0.94],
  [0.2, 0.95],
  [0.2, 1],
  [0, 1],
] as const

/** A cushion: a ball that is pressed towards a box. */
function bag(): BufferGeometry {
  const shape = new SphereGeometry(0.5, 10, 7)
  const at = shape.getAttribute('position')
  const pressed = (value: number, power: number) =>
    (Math.sign(value) * (Math.abs(value) * 2) ** power) / 2
  for (let i = 0; i < at.count; i++) {
    at.setXYZ(i, pressed(at.getX(i), 0.62), pressed(at.getY(i), 0.7), at.getZ(i) * 0.9)
  }
  shape.computeVertexNormals()
  return onGround(shape)
}

const NEAR: Readonly<Record<PackageShape, () => BufferGeometry>> = {
  box: () => onGround(new BoxGeometry(1, 1, 1)),
  can: () => onGround(new CylinderGeometry(0.5, 0.5, 1, 12)),
  bottle: () =>
    new LatheGeometry(
      PROFILE.map((point) => new Vector2(...point)),
      10,
    ),
  bag,
  ball: () => onGround(new IcosahedronGeometry(0.5, 1)),
}

/** From far away nobody sees more than a block, or that a fruit has few corners. */
const FAR: Readonly<Record<'block' | 'ball', () => BufferGeometry>> = {
  block: () => onGround(new BoxGeometry(0.92, 1, 0.92)),
  ball: () => onGround(new IcosahedronGeometry(0.52, 0)),
}

/** The sides of the piece of floor whose packages change together from near to far, in metres. */
const PIECE = 12

interface Item {
  readonly shape: PackageShape
  readonly place: Matrix4
  readonly colour: Color
  /** Whether it can be seen from far away. What stands behind another package cannot. */
  readonly isInFront: boolean
}

/** The packages on a piece of the floor. At most one of the two groups is in the picture. */
export interface GoodsPiece {
  readonly around: Box3
  readonly near: Group
  readonly far: Group
}

/** What `Goods` makes. */
export interface BuiltGoods {
  readonly object: Group
  readonly pieces: readonly GoodsPiece[]
  /** The blocks of every piece together, for when none of them is near. */
  readonly all: Group
}

/** A piece of the floor shows its packages when the camera comes so near, in metres, and not beyond. */
const [NEARER, FURTHER] = [17, 20]

/**
 * Packages far from the camera `at` are only blocks. A hall is so long that this differs from one end
 * to the other. With `near` all are packages, and with `both` everything is there at once.
 */
export function showGoods(
  { pieces, all }: BuiltGoods,
  at: Vector3,
  show: 'byDistance' | 'near' | 'both' = 'byDistance',
): void {
  const isBoth = show === 'both'
  for (const { around, near, far } of pieces) {
    const isShown = near.visible && !far.visible
    near.visible =
      show !== 'byDistance' || around.distanceToPoint(at) < (isShown ? FURTHER : NEARER)
    far.visible = isBoth || !near.visible
  }
  // When no piece is near, the blocks of all of them are drawn in one go.
  const isFar = !pieces.some(({ near }) => near.visible)
  all.visible = isBoth || isFar
  if (isFar) for (const { far } of pieces) far.visible = false
}

/** All packages and all fruit of one storey. Those of one shape are drawn in one go. */
export class Goods {
  private readonly pieces = new Map<string, Item[]>()

  /** As `chilledGoods`, they stand in one cabinet, which changes as a whole. */
  constructor(private readonly kind: 'goods' | 'chilledGoods' = 'goods') {}

  /** How many there are. */
  get count(): number {
    return [...this.pieces.values()].reduce((sum, items) => sum + items.length, 0)
  }

  /** `place` also says how large it is. */
  put(shape: PackageShape, place: Matrix4, colour: string | Color, isInFront = true): void {
    const at = new Vector3().setFromMatrixPosition(place)
    const key =
      this.kind === 'goods'
        ? `${String(Math.floor(at.x / PIECE))} ${String(Math.floor(at.z / PIECE))}`
        : ''
    const items = this.pieces.get(key) ?? []
    items.push({ shape, place, colour: new Color(colour), isInFront })
    this.pieces.set(key, items)
  }

  build(materials: Materials): BuiltGoods {
    const object = new Group()
    const material = materials[this.kind]
    const pieces = [...this.pieces.values()].map((items): GoodsPiece => {
      const [near, far] = [new Group(), new Group()]
      for (const shape of ['box', 'can', 'bottle', 'bag', 'ball'] as const) {
        const those = items.filter((item) => item.shape === shape)
        add(near, NEAR[shape](), those, material, shape !== 'ball' && shape !== 'bag')
      }
      addFar(far, items, material)
      const around = new Box3().setFromPoints(
        items.map(({ place }) => new Vector3().setFromMatrixPosition(place)),
      )
      near.visible = false
      object.add(near, far)
      return { around, near, far }
    })
    const all = new Group()
    if (this.kind === 'goods') addFar(all, [...this.pieces.values()].flat(), material)
    all.visible = false
    object.add(all)
    return { object, pieces, all }
  }
}

/** The blocks that stand for these from far away. */
function addFar(to: Group, items: readonly Item[], material: NodeMaterial): void {
  const seen = items.filter(({ isInFront }) => isInFront)
  const isBall = ({ shape }: Item) => shape === 'ball'
  add(to, FAR.ball(), seen.filter(isBall), material, false)
  add(
    to,
    FAR.block(),
    seen.filter((item) => !isBall(item)),
    material,
    true,
  )
}

function add(
  to: Group,
  shape: BufferGeometry,
  items: readonly Item[],
  material: NodeMaterial,
  hasBand: boolean,
): void {
  if (items.length === 0) return
  const tints = new Float32Array(items.length * 3)
  items.forEach(({ colour }, i) => colour.toArray(tints, i * 3))
  const { count } = shape.getAttribute('position')
  shape.setAttribute('tint', new InstancedBufferAttribute(tints, 3))
  shape.setAttribute('band', new BufferAttribute(new Float32Array(count).fill(hasBand ? 1 : 0), 1))
  const mesh = new InstancedMesh(shape, material, items.length)
  items.forEach(({ place }, i) => {
    mesh.setMatrixAt(i, place)
  })
  mesh.name = 'goods'
  // What they stand on throws a shadow that is as large.
  mesh.receiveShadow = true
  to.add(mesh)
}

/** A place in a building, turned around its height first and then tilted towards the viewer. */
export function placeAt(at: Point, turn = 0, tilt = 0, size: Point = [1, 1, 1]): Matrix4 {
  const turned = new Quaternion().setFromEuler(new Euler(tilt, turn, 0, 'YXZ'))
  return new Matrix4().compose(new Vector3(...at), turned, new Vector3(...size))
}

interface ShelfOptions {
  /** How many stand behind each other. */
  rows?: number
  /** The share of the places that is empty. */
  gaps?: number
  /** The most of one product side by side. */
  run?: number
  /** Whether nothing is above it, so that one also sees what stands at the back. */
  isTop?: boolean
}

/**
 * Fills a shelf with runs of the same product, side by side as in a real shop. `shelf` is the middle of
 * its floor, and it is open along z. It is so wide, high and deep.
 */
export function fillShelf(
  goods: Goods,
  shelf: Matrix4,
  [width, height, depth]: Point,
  products: readonly Product[],
  random: () => number,
  { rows = 2, gaps = 0.05, run = 6, isTop = false }: ShelfOptions = {},
): void {
  const between = (a: number, b: number) => a + random() * (b - a)
  const pick = <T>(all: readonly T[]): T | undefined => all[Math.floor(random() * all.length)]
  let x = -width / 2 + 0.03
  while (x < width / 2 - 0.08) {
    const product = pick(products)
    if (!product) return
    const { shape } = product
    const wide = product.width * between(0.92, 1.1)
    const high = Math.min(height * 0.93, product.height * between(0.9, 1.12))
    const colour = pick(product.colours) ?? '#ffffff'
    const fits = Math.floor((height * 0.93) / high)
    const most = shape === 'box' ? 3 : shape === 'can' ? 2 : 1
    const stacked = Math.max(1, Math.min(most, fits))
    const deep =
      shape === 'box' ? Math.min((depth / rows) * 0.92, Math.max(0.2, wide)) : wide * 0.97
    const count = 2 + Math.floor(random() * Math.max(1, run - 1))
    for (let i = 0; i < count && x + wide < width / 2; i++, x += wide + 0.006) {
      if (random() < gaps) continue
      for (let row = 0; row < rows; row++) {
        for (let level = 0; level < stacked; level++) {
          if (level > 0 && level === stacked - 1 && random() < 0.25) continue
          const z = depth / 2 - deep / 2 - (row * depth) / rows - between(0, 0.012)
          const own = placeAt([x + wide / 2, level * high, z], between(-0.03, 0.03), 0, [
            wide * 0.97,
            high,
            deep,
          ])
          // The board above hides the second row, except on the highest one.
          goods.put(shape, own.premultiply(shelf), colour, row === 0 || isTop)
        }
      }
    }
    x += 0.012
  }
}

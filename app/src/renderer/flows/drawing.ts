import {
  BufferAttribute,
  type BufferGeometry,
  type Color,
  DataTexture,
  DoubleSide,
  Float32BufferAttribute,
  FloatType,
  Group,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  Mesh,
  MeshBasicNodeMaterial,
  type Node,
  RGBAFormat,
  type TextureNode,
} from 'three/webgpu'
import {
  attribute,
  cameraFar,
  cameraNear,
  cameraPosition,
  cos,
  cross,
  float,
  fract,
  int,
  ivec2,
  max,
  mix,
  mod,
  normalGeometry,
  normalize,
  perspectiveDepthToViewZ,
  positionGeometry,
  positionView,
  sin,
  smoothstep,
  texture,
  uv,
  varying,
  vec2,
  vec3,
} from 'three/tsl'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { Chosen, isSame } from '../scene/chosen'
import { belowCut } from '../scene/fade'
import { lengthOf, pipe, roundCorners, spacedEvenly } from '../scene/geometry'
import { hiddenInDepth } from '../scene/materials'
import type { Stream } from './streams'

/**
 * The most streams that can be drawn at once. A supermarket has about 3,500. It is also as many rows as a
 * texture has on every graphics card.
 */
export const MOST = 8192
/** The points of the line of each. */
const POINTS = 96
/**
 * Numbers of four parts that each stream has: its movement, the colour of its start and whether it
 * is water or refrigerant, the colour of its end and which way its pulses go, and its streaks. Only electricity has
 * pulses.
 */
const VALUES = 4

/** Streaks for each metre, by what the stream is. */
const STREAKS = {
  duct: 26,
  part: 60,
  room: 14,
  outdoors: 34,
  pipe: 70,
  cable: 0,
  rising: 11,
  falling: 8,
} as const

/** After 1000 m the pattern starts anew, so this many metres hold a whole number of pulses. */
const PULSES_PER_METRE = 0.55

/** What is weaker than this cannot be seen in the picture. */
const UNSEEN = 0.002
/** For how many frames a stream that has gone is still drawn at least, so that few make a new list. */
const LINGERS = 30

/** What the shader needs of a stream at one moment. */
export interface Shown {
  /** How far it has moved, in metres. */
  travel: number
  /** In m/s. Below zero, it goes backwards. */
  speed: number
  /** How strongly it moves, from 0 to 1. */
  strength: number
  /** How much of it can be seen in the chosen view, from 0 to 1. */
  level: number
  start: Color
  end: Color
}

/** A repeatable stand-in for Math.random, so that every film of a building looks the same. */
function random(seed: number): () => number {
  let state = seed
  return () => {
    state = (state * 1664525 + 1013904223) % 4294967296
    return state / 4294967296
  }
}

function numbers(width: number, height: number): DataTexture {
  const data = new DataTexture(
    new Float32Array(width * height * 4),
    width,
    height,
    RGBAFormat,
    FloatType,
  )
  data.needsUpdate = true
  return data
}

const dataOf = (map: DataTexture) => map.image.data as Float32Array

/**
 * Draws all streams with two meshes: a skin of colour in each duct and pipe and on each cable, and
 * streaks that move along. What changes from frame to frame is in one small texture, so more streams cost
 * little. Streams that cannot be seen, because they stand still or belong to another system, are left out.
 */
export class StreamDrawing {
  readonly object = new Group()
  private meshes: Mesh[] = []
  /** Along the line of each stream: the place, and its whole length. */
  private readonly lines = numbers(POINTS, MOST)
  private readonly values = numbers(VALUES, MOST)
  private readonly skin: MeshBasicNodeMaterial
  private readonly streak: MeshBasicNodeMaterial
  private lengths: number[] = []
  private streams: readonly Stream[] = []
  private skins: Drawn | null = null
  private streaks: Drawn | null = null

  /** `depth` is that of the scene, to hide what is behind something solid. */
  constructor(depth: Node<'float'>) {
    this.object.name = 'streams'
    const linesNode = texture(this.lines)
    const valuesNode = texture(this.values)
    this.skin = createSkin(valuesNode, depth)
    this.streak = createStreak(linesNode, valuesNode, depth)
  }

  /** Draws these streams in place of those before. Gives how long each one is, in metres. */
  build(streams: readonly Stream[]): readonly number[] {
    for (const { geometry } of this.meshes) geometry.dispose()
    this.meshes = []
    this.object.clear()
    if (streams.length > MOST) console.warn(`Only the first ${String(MOST)} streams are drawn`)
    const drawn = streams.slice(0, MOST)
    this.streams = drawn
    const rounded = drawn.map(({ route, bend }) => roundCorners(route, bend))
    this.lengths = rounded.map(lengthOf)

    const lines = dataOf(this.lines)
    const values = dataOf(this.values).fill(0)
    rounded.forEach((line, row) => {
      spacedEvenly(line, POINTS).forEach((at, i) => {
        lines.set([...at, this.lengths[row] ?? 0], (row * POINTS + i) * 4)
      })
      const stream = drawn[row]
      if (stream) values.set(sizesOf(stream), (row * VALUES + 3) * 4)
    })
    this.lines.needsUpdate = true

    const skins = drawn.map((stream, row) => {
      if (!stream.isFull) return null
      const { medium, radius } = stream
      // Air is seen around its duct and pulses around their cable. Water is seen inside its pipe,
      // which is cut open.
      const [size, sides] = {
        air: [radius * 1.04, 40] as const,
        water: [radius * 0.84, 14] as const,
        refrigerant: [radius * 0.84, 14] as const,
        electricity: [radius * 1.35, 8] as const,
      }[medium]
      const skin = pipe(rounded[row] ?? [], size, 0, sides)
      const metres = skin.getAttribute('uv')
      const length = this.lengths[row] ?? 1
      const along = Array.from({ length: metres.count }, (_, i) => metres.getX(i) / length)
      return skin
        .setAttribute('along', new Float32BufferAttribute(along, 1))
        .setAttribute('stream', new Float32BufferAttribute(along.fill(row), 1))
    })
    this.skins = this.skinsOf(skins)
    this.streaks = this.streaksOf(drawn)
    return this.lengths
  }

  /** Sets how the stream with this number looks now. */
  show(row: number, { travel, speed, strength, level, start, end }: Shown): void {
    if (row >= this.lengths.length) return
    const share = travel / (this.lengths[row] ?? 1)
    const at = row * VALUES * 4
    const values = dataOf(this.values)
    // A pattern that starts anew after so many metres does so once in ten minutes or more.
    values.set([travel % 1000, share - Math.floor(share), strength, level], at)
    const medium = this.streams[row]?.medium
    const isWater = medium === 'water' || medium === 'refrigerant' ? 1 : 0
    const pulses = medium === 'electricity' ? (speed < 0 ? -1 : 1) : 0
    this.skins?.set(row, level * (isWater === 1 ? 1 : strength) > UNSEEN)
    this.streaks?.set(row, level * strength > UNSEEN)
    values.set([start.r, start.g, start.b, isWater, end.r, end.g, end.b, pulses], at + 4)
  }

  /** Call this once when all streams have their look. */
  update(): void {
    this.values.needsUpdate = true
    this.skins?.update()
    this.streaks?.update()
  }

  private add(mesh: Mesh, order: number): void {
    mesh.frustumCulled = false
    mesh.renderOrder = order
    this.meshes.push(mesh)
    this.object.add(mesh)
  }

  private skinsOf(skins: readonly (BufferGeometry | null)[]): Drawn | null {
    const all = skins.filter((it) => it !== null)
    if (all.length === 0) return null
    const geometry = mergeGeometries(all)
    const counts = skins.map((it) => it?.index?.count ?? 0)
    const corners = new Chosen(
      BufferAttribute,
      Uint32Array.from(geometry.index?.array ?? []),
      counts,
    )
    geometry.setIndex(corners.attribute)
    this.add(new Mesh(geometry, this.skin), 1)
    return new Drawn(skins.length, (rows) => {
      geometry.setDrawRange(0, corners.put(rows))
    })
  }

  private streaksOf(streams: readonly Stream[]): Drawn {
    const next = random(1)
    const rows: number[] = []
    const seeds: number[] = []
    const counts = streams.map((stream, row) =>
      Math.ceil((this.lengths[row] ?? 0) * STREAKS[kindOf(stream)]),
    )
    counts.forEach((count, row) => {
      for (let i = 0; i < count; i++) {
        rows.push(row)
        seeds.push(next(), next(), next(), next())
      }
    })
    const stream = new Chosen(InstancedBufferAttribute, new Float32Array(rows), counts)
    const seed = new Chosen(InstancedBufferAttribute, new Float32Array(seeds), counts, 4)
    const geometry = new InstancedBufferGeometry()
      .setAttribute(
        'position',
        new Float32BufferAttribute([-0.5, -0.5, 0, 0.5, -0.5, 0, 0.5, 0.5, 0, -0.5, 0.5, 0], 3),
      )
      .setAttribute('stream', stream.attribute)
      .setAttribute('seed', seed.attribute)
      .setIndex([0, 1, 2, 0, 2, 3])
    this.add(new Mesh(geometry, this.streak), 2)
    return new Drawn(streams.length, (rows) => {
      geometry.instanceCount = stream.put(rows)
      seed.put(rows)
    })
  }
}

/** Which streams are drawn. A new list is made when one appears, and later when one has gone. */
class Drawn {
  private readonly isSeen: boolean[]
  private rows: readonly number[] = []
  private frames = 0

  /** `draw` draws the streams with these numbers, and no others. */
  constructor(
    count: number,
    private readonly draw: (rows: readonly number[]) => void,
  ) {
    this.isSeen = Array.from({ length: count }, () => false)
    draw([])
  }

  set(row: number, isSeen: boolean): void {
    this.isSeen[row] = isSeen
  }

  update(): void {
    this.frames++
    const rows = this.isSeen.flatMap((it, row) => (it ? [row] : []))
    if (isSame(rows, this.rows)) return
    const before = new Set(this.rows)
    if (this.frames < LINGERS && rows.every((row) => before.has(row))) return
    this.frames = 0
    this.rows = rows
    this.draw(rows)
  }
}

function kindOf(stream: Stream): keyof typeof STREAKS {
  const { medium, isFull, spreads, endsAs, risesIn, fallsIn, sinksIn } = stream
  if (fallsIn !== undefined) return 'falling'
  if (risesIn !== undefined || sinksIn !== undefined) return 'rising'
  if (medium === 'water' || medium === 'refrigerant') return 'pipe'
  if (medium === 'electricity') return 'cable'
  if (isFull) return 'duct'
  if (spreads === 'evenly') return 'part'
  return endsAs === undefined ? 'outdoors' : 'room'
}

/** The width and the length of the streaks, how far from the middle they are, and how they spread. */
function sizesOf(stream: Stream): [number, number, number, number] {
  const { medium, radius, spreads } = stream
  const spread = { evenly: 0, outwards: 1, inwards: -1 }[spreads]
  if (medium === 'water' || medium === 'refrigerant')
    return [radius * 0.35, 0.07, radius * 0.7, spread]
  if (kindOf(stream) === 'falling') return [0.018, 0.5, radius * 0.86, spread]
  return [0.014, kindOf(stream) === 'part' ? 0.16 : 0.32, radius * 0.86, spread]
}

type Read = (value: number) => Node<'vec4'>

function readerOf(values: TextureNode): Read {
  const row = int(attribute<'float'>('stream', 'float').add(0.5))
  return (value) => values.load(ivec2(value, row))
}

/** 1 where nothing solid is in front, and 0 where something is. `allowed` is in metres. */
function isInSight(depth: Node<'float'>, allowed: Node<'float'> | number): Node<'float'> {
  const solid = perspectiveDepthToViewZ(depth, cameraNear, cameraFar)
  // The scene is drawn a little beside this from frame to frame, which matters more far away.
  const tolerance = positionView.z.abs().mul(0.0008).add(allowed)
  return smoothstep(tolerance.negate(), 0, positionView.z.sub(solid).add(tolerance.mul(0.5)))
}

/**
 * Soft random spots from 0 to 1, along a stream and around it, where there are `sides` of them. They
 * close around it without a seam.
 */
function bands(along: Node<'float'>, sides: number): Node<'float'> {
  const at = vec2(along, uv().y.mul(sides))
  const [cell, inside] = [at.floor(), at.fract()]
  const eased = inside.mul(inside).mul(vec2(3).sub(inside.mul(2)))
  const spot = (x: number, y: number) =>
    fract(sin(vec2(cell.x.add(x), mod(cell.y.add(y), sides)).dot(vec2(41.3, 289.1))).mul(45758.5))
  return mix(mix(spot(0, 0), spot(1, 0), eased.x), mix(spot(0, 1), spot(1, 1), eased.x), eased.y)
}

function createSkin(values: TextureNode, depth: Node<'float'>): MeshBasicNodeMaterial {
  const read = readerOf(values)
  const [motion, start, end, streaks] = [read(0), read(1), read(2), read(3)]
  const [travel, strength, level] = [varying(motion.x), varying(motion.z), varying(motion.w)]
  const isWater = varying(start.w) as unknown as Node<'float'>
  const pulses = varying(end.w) as unknown as Node<'float'>
  const isCable = pulses.abs()

  const moved = uv().x.sub(travel)
  const pattern = smoothstep(0.45, 0.95, bands(moved.mul(2.3), 5))
    .mul(0.6)
    .add(smoothstep(0.6, 1, bands(moved.mul(5), 9)).mul(0.4))

  // A bright head with a tail behind it, whichever way it goes. All of the cable glows a little.
  const pulse = fract(moved.mul(pulses).mul(PULSES_PER_METRE)).pow(10)

  const material = new MeshBasicNodeMaterial({ transparent: true, depthWrite: false, fog: false })
  material.maskNode = belowCut
  // From far away a thin pipe would be less than a pixel wide.
  const away = cameraPosition.sub(positionGeometry).length()
  const wider = max(0, away.mul(mix(0.0011, 0.0019, isCable)).sub(streaks.z.div(0.7))).mul(
    max(isWater, isCable),
  )
  material.positionNode = positionGeometry.add(normalGeometry.mul(wider))
  const share = varying(attribute<'float'>('along', 'float')) as unknown as Node<'float'>
  const colour = mix(varying(start.rgb), varying(end.rgb), share)
  // Brighter bands that move along, of the same colour, so that it still tells the temperature.
  const lighter = mix(pattern.mul(strength).mul(isWater).mul(0.3), pulse.mul(0.6), isCable)
  material.colorNode = mix(colour, vec3(1), lighter)
  const air = pattern.mul(0.4).add(0.42).mul(strength)
  const water = float(0.92)
  const cable = pulse.mul(2).add(0.45).mul(strength).min(1)
  material.opacityNode = mix(mix(air, water, isWater), cable, isCable)
    .mul(level)
    .mul(isInSight(depth, mix(0.02, 0.002, max(isWater, isCable))))
    .mul(hiddenInDepth.oneMinus())
  return material
}

function createStreak(
  lines: TextureNode,
  values: TextureNode,
  depth: Node<'float'>,
): MeshBasicNodeMaterial {
  const read = readerOf(values)
  const [motion, first, last, streaks] = [read(0), read(1), read(2), read(3)]
  const row = int(attribute<'float'>('stream', 'float').add(0.5))
  const lineAt = (share: Node<'float'>): Node<'vec4'> => {
    const point = share.clamp(0, 1).mul(POINTS - 1)
    const before = int(point.floor().min(POINTS - 2))
    const load = (index: Node<'int'>) => lines.load(ivec2(index, row)) as unknown as Node<'vec4'>
    return mix(load(before), load(before.add(1)), point.sub(float(before)))
  }

  const seed = attribute<'vec4'>('seed', 'vec4')
  const along = fract(seed.x.add(motion.y))
  const middle = lineAt(along)
  const near = float(0.03).div(max(middle.w, 0.05)).add(0.004)
  const direction = normalize(
    lineAt(along.add(near))
      .xyz.sub(lineAt(along.sub(near)).xyz)
      .add(vec3(1e-5)),
  )
  const up = mix(vec3(0, 1, 0), vec3(1, 0, 0), direction.y.abs().greaterThan(0.9).select(1, 0))
  const right = normalize(cross(direction, up))
  const angle = seed.y.mul(Math.PI * 2)
  const opened = smoothstep(0, 0.35, along).mul(1.1).add(0.12)
  const closing = smoothstep(1, 0.4, along).mul(0.9).add(0.35)
  const spread = streaks.w
    .greaterThan(0.5)
    .select(opened, streaks.w.lessThan(-0.5).select(closing, float(1)))
  const across = right
    .mul(cos(angle))
    .add(cross(direction, right).mul(sin(angle)))
    .mul(seed.z.sqrt().mul(streaks.z).mul(spread))
  const centre = middle.xyz.add(across)
  const eye = cameraPosition.sub(centre)
  const sideways = normalize(cross(direction, normalize(eye)))
  const width = streaks.x.mul(seed.y.mul(0.6).add(0.7)).max(eye.length().mul(0.0011))
  const length = streaks.y.mul(seed.w.mul(0.8).add(0.6))

  const material = new MeshBasicNodeMaterial({
    transparent: true,
    depthWrite: false,
    side: DoubleSide,
    // Each streak faces the camera, so nothing is behind it. Otherwise all are drawn twice.
    forceSinglePass: true,
    fog: false,
  })
  material.maskNode = belowCut
  material.positionNode = centre
    .add(direction.mul(positionGeometry.x).mul(length))
    .add(sideways.mul(positionGeometry.y).mul(width))
  const corner = varying(positionGeometry.xy.mul(2)) as unknown as Node<'vec2'>
  const isThere = varying(
    smoothstep(0, 0.06, along)
      .mul(smoothstep(1, 0.94, along))
      .mul(motion.z)
      .mul(motion.w),
  ) as unknown as Node<'float'>
  const colour = varying(mix(first.rgb, last.rgb, along)) as unknown as Node<'vec3'>
  const isWater = varying(first.w) as unknown as Node<'float'>
  // On top of water of the same colour only a lighter one can be seen.
  material.colorNode = mix(colour, vec3(1), isWater.mul(0.55))
  // A bright head with a tail
  const tail = smoothstep(-1, 1, corner.x).mul(0.75).add(0.25)
  const shape = smoothstep(1, 0.1, corner.y.abs())
    .mul(smoothstep(1, 0.5, corner.x.abs()))
    .mul(tail)
  material.opacityNode = shape
    .mul(isThere)
    .mul(isInSight(depth, 0.004))
    .mul(hiddenInDepth.oneMinus())
  return material
}

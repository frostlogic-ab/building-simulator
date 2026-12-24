import {
  AdditiveBlending,
  Color,
  DoubleSide,
  Float32BufferAttribute,
  Group,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  Mesh,
  MeshBasicNodeMaterial,
  type Node,
} from 'three/webgpu'
import {
  attribute,
  cameraPosition,
  cos,
  cross,
  float,
  fract,
  mix,
  mx_noise_float,
  normalView,
  normalize,
  positionGeometry,
  positionViewDirection,
  sin,
  smoothstep,
  uv,
  varying,
  vec3,
} from 'three/tsl'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { distance, lengthOf, roundCorners, slice } from '../polyline'
import { bendRadius, type Pipe } from './pipes'
import { tube } from './tube'

/** Colour of water by temperature in °C, from the 3D design. */
const WATER_COLOURS: readonly (readonly [celsius: number, colour: Color])[] = (
  [
    [4, '#2466ff'],
    [12, '#2f9bff'],
    [18, '#7fd9ff'],
    [25, '#ffe3b0'],
    [36, '#ffa646'],
    [50, '#ff6426'],
    [70, '#ff3318'],
    [95, '#ff1a30'],
  ] as const
).map(([celsius, colour]) => [celsius, new Color(colour)])

export function waterColour(celsius: number): Color {
  const above = WATER_COLOURS.findIndex(([limit]) => celsius <= limit)
  const [upperLimit, upper] = WATER_COLOURS.at(above) ?? [0, new Color()]
  const [lowerLimit, lower] = WATER_COLOURS[above - 1] ?? [upperLimit, upper]
  if (upperLimit <= lowerLimit) return upper.clone()
  return lower.clone().lerp(upper, (celsius - lowerLimit) / (upperLimit - lowerLimit))
}

const STREAKS_PER_METRE = 70

/**
 * The moving water. Every pipe gets a glowing skin whose pattern travels with the water, and
 * the cut-open pieces also get streaks inside. All of it follows `time` and nothing else.
 */
export function createFlows(pipes: readonly Pipe[], time: Node<'float'>): Group {
  const group = new Group()
  group.add(createSkins(pipes, time), createStreaks(pipes, time))
  for (const flow of group.children) {
    flow.frustumCulled = false
    flow.renderOrder = 5
  }
  return group
}

function createSkins(pipes: readonly Pipe[], time: Node<'float'>): Mesh {
  const geometry = mergeGeometries(
    pipes.map((pipe, i) => {
      const line = roundCorners(pipe.route, bendRadius(pipe))
      const length = lengthOf(line)
      const skin = tube(line, pipe.radius * 1.14, 20)
      const [from, to] = pipe.temperature.map(waterColour) as [Color, Color]
      const metres = skin.getAttribute('uv')
      const colours: number[] = []
      const flow: number[] = []
      for (let k = 0; k < metres.count; k++) {
        colours.push(
          ...from
            .clone()
            .lerp(to, metres.getX(k) / length)
            .toArray(),
        )
        flow.push(length, pipe.speed, i * 7.3)
      }
      return skin
        .setAttribute('waterColour', new Float32BufferAttribute(colours, 3))
        .setAttribute('flow', new Float32BufferAttribute(flow, 3))
    }),
  )

  const flow = attribute<'vec3'>('flow', 'vec3')
  const metres = uv().x
  const around = uv().y.mul(Math.PI * 2)
  const moved = metres.sub(time.mul(flow.y)).add(flow.z)
  const noise = (along: number, across: number) =>
    mx_noise_float(
      vec3(moved.mul(along), cos(around).mul(across), sin(around).mul(across).add(flow.z)),
    )
      .mul(0.5)
      .add(0.5)
  const pattern = float(0.24)
    .add(smoothstep(0.4, 0.72, noise(1.7, 0.9)).mul(0.8))
    .add(smoothstep(0.54, 0.76, noise(4.2, 1.8)).mul(0.9))
  const facing = normalView.dot(positionViewDirection).abs().mul(0.65).add(0.35)
  const along = metres.div(flow.x)
  const ends = smoothstep(0, 0.012, along)
    .mul(smoothstep(1, 0.988, along))
    .mul(0.6)
    .add(0.4)

  const material = new MeshBasicNodeMaterial({
    transparent: true,
    depthWrite: false,
    blending: AdditiveBlending,
  })
  material.colorNode = attribute<'vec3'>('waterColour', 'vec3').mul(pattern).mul(facing).mul(ends)
  const mesh = new Mesh(geometry, material)
  mesh.name = 'flow-skins'
  return mesh
}

/** A repeatable stand-in for Math.random, so every run and every export looks the same. */
function random(seed: number): () => number {
  let state = seed
  return () => {
    state = (state * 1664525 + 1013904223) % 4294967296
    return state / 4294967296
  }
}

function createStreaks(pipes: readonly Pipe[], time: Node<'float'>): Mesh {
  const next = random(1)
  const starts: number[] = []
  const ends: number[] = []
  const colours: number[] = []
  const seeds: number[] = []
  const flow: number[] = []
  for (const pipe of pipes) {
    if (!pipe.cutOpen) continue
    const line = slice(roundCorners(pipe.route, bendRadius(pipe)), ...pipe.cutOpen)
    const [start, end] = [line.at(0), line.at(-1)]
    if (!start || !end) continue
    const count = Math.round(distance(start, end) * STREAKS_PER_METRE)
    const colour = waterColour((pipe.temperature[0] + pipe.temperature[1]) / 2)
    for (let i = 0; i < count; i++) {
      starts.push(...start)
      ends.push(...end)
      colours.push(...colour.toArray())
      seeds.push(next(), next(), next(), next())
      flow.push(pipe.speed, pipe.radius)
    }
  }

  const geometry = new InstancedBufferGeometry()
  geometry.setAttribute(
    'position',
    new Float32BufferAttribute([-0.5, -0.5, 0, 0.5, -0.5, 0, 0.5, 0.5, 0, -0.5, 0.5, 0], 3),
  )
  geometry.setIndex([0, 1, 2, 0, 2, 3])
  const perStreak = (name: string, values: number[], size: number) =>
    geometry.setAttribute(name, new InstancedBufferAttribute(new Float32Array(values), size))
  perStreak('start', starts, 3)
  perStreak('end', ends, 3)
  perStreak('waterColour', colours, 3)
  perStreak('seed', seeds, 4)
  perStreak('flow', flow, 2)
  geometry.instanceCount = starts.length / 3

  const start = attribute<'vec3'>('start', 'vec3')
  const end = attribute<'vec3'>('end', 'vec3')
  const seed = attribute<'vec4'>('seed', 'vec4')
  const flowing = attribute<'vec2'>('flow', 'vec2')
  const route = end.sub(start)
  const direction = normalize(route)
  const speed = flowing.x.mul(seed.w.mul(0.5).add(0.75))
  const along = fract(seed.x.add(time.mul(speed).div(route.length())))
  // Two directions across the pipe, and a place on that disc.
  const up = mix(vec3(0, 1, 0), vec3(1, 0, 0), direction.y.abs().greaterThan(0.9).select(1, 0))
  const right = normalize(cross(direction, up))
  const angle = seed.y.mul(Math.PI * 2)
  const across = right
    .mul(cos(angle))
    .add(cross(direction, right).mul(sin(angle)))
    .mul(seed.z.sqrt().mul(flowing.y).mul(0.85))
  const centre = mix(start, end, along).add(across)
  const width = normalize(cross(direction, normalize(cameraPosition.sub(centre))))
  const streakLength = seed.w.mul(0.09).add(0.05)

  const material = new MeshBasicNodeMaterial({
    transparent: true,
    depthWrite: false,
    blending: AdditiveBlending,
    side: DoubleSide,
  })
  material.positionNode = centre
    .add(direction.mul(positionGeometry.x).mul(streakLength))
    .add(width.mul(positionGeometry.y).mul(0.007))
  const corner = varying(positionGeometry.xy.mul(2))
  const fade = varying(smoothstep(0, 0.06, along).mul(smoothstep(1, 0.94, along)))
  const shape = smoothstep(1, 0, corner.y.abs()).mul(smoothstep(1, 0.2, corner.x.abs()))
  material.colorNode = mix(attribute<'vec3'>('waterColour', 'vec3'), vec3(1), 0.35)
    .mul(shape)
    .mul(fade)
    .mul(2.6)
  const mesh = new Mesh(geometry, material)
  mesh.name = 'flow-streaks'
  return mesh
}

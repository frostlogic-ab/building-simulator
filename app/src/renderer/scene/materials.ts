import {
  CanvasTexture,
  Color,
  type ColorRepresentation,
  MeshBasicNodeMaterial,
  DoubleSide,
  MeshStandardNodeMaterial,
  type Node,
  type NodeMaterial,
  type Object3D,
  RepeatWrapping,
  SRGBColorSpace,
  type Texture,
  TextureLoader,
  Vector2,
} from 'three/webgpu'
import {
  attribute,
  bool,
  bumpMap,
  cameraPosition,
  clamp,
  color,
  distance,
  float,
  floor,
  Fn,
  fract,
  fwidth,
  int,
  luminance,
  max,
  min,
  mix,
  modelWorldMatrix,
  mx_noise_float,
  normalGeometry,
  normalLocal,
  normalMap,
  normalWorld,
  positionGeometry,
  positionLocal,
  positionViewDirection,
  positionWorld,
  sin,
  smoothstep,
  step,
  texture,
  transformNormalToView,
  uniform,
  uniformArray,
  uv,
  varying,
  vec2,
  vec3,
  vec4,
} from 'three/tsl'
import brickColour from '../../../../assets/textures/brick-colour.jpg'
import brickNormal from '../../../../assets/textures/brick-normal.jpg'
import concreteColour from '../../../../assets/textures/concrete-colour.jpg'
import concreteNormal from '../../../../assets/textures/concrete-normal.jpg'
import oakColour from '../../../../assets/textures/oak-colour.jpg'
import oakNormal from '../../../../assets/textures/oak-normal.jpg'
import plankColour from '../../../../assets/textures/plank-colour.jpg'
import plankNormal from '../../../../assets/textures/plank-normal.jpg'
import rockColour from '../../../../assets/textures/rock-colour.jpg'
import rockNormal from '../../../../assets/textures/rock-normal.jpg'
import snowColour from '../../../../assets/textures/snow-colour.jpg'
import snowNormal from '../../../../assets/textures/snow-normal.jpg'
import soilColour from '../../../../assets/textures/soil-colour.jpg'
import soilNormal from '../../../../assets/textures/soil-normal.jpg'
import { OUTFITS, PARTS } from '../people/outfits'
import { belowCut, dimmable, dimmed, faded, shadowMask, solidMask, stipple } from './fade'
import { daytime, farSun, skyBehind } from './sky'
import { wordsTexture } from './words'

interface Surface {
  color: ColorRepresentation
  roughness: number
  metalness?: number
}

/** Colours and roughness from the 3D design. */
const SURFACES = {
  wall: { color: 0xf6f3ee, roughness: 0.9 },
  /** Where a wall, floor or roof is cut open. */
  cut: { color: 0x2b3136, roughness: 0.85 },
  white: { color: 0xf4f4f2, roughness: 0.45 },
  dark: { color: 0x23282d, roughness: 0.55 },
  black: { color: 0x101316, roughness: 0.4 },
  frame: { color: 0x2a2f34, roughness: 0.4, metalness: 0.7 },
  steel: { color: 0xc4c9cc, roughness: 0.32, metalness: 0.95 },
  galvanised: { color: 0xb9c0c4, roughness: 0.38, metalness: 0.9 },
  aluminium: { color: 0xdfe3e5, roughness: 0.28, metalness: 0.9 },
  copper: { color: 0xd98a5b, roughness: 0.24, metalness: 1 },
  brass: { color: 0xd8b25e, roughness: 0.3, metalness: 1 },
  /** The painted sheet metal around equipment. */
  casing: { color: 0xe9edee, roughness: 0.38, metalness: 0.15 },
  /** The white sheet steel inside a cold room. */
  coldPanel: { color: 0xf7fafb, roughness: 0.3, metalness: 0.05 },
  insulation: { color: 0xd3d7d8, roughness: 0.35, metalness: 0.6 },
  foam: { color: 0x1c1f22, roughness: 0.95 },
  red: { color: 0xb23a2b, roughness: 0.42 },
  /** The water in a borehole that is cut open, around its pipes. */
  borehole: { color: 0x0d1215, roughness: 0.35 },
  blue: { color: 0x2c5f96, roughness: 0.42 },
  green: { color: 0x3c6e5b, roughness: 0.5 },
  rust: { color: 0xa4563a, roughness: 0.92 },
  felt: { color: 0x878d90, roughness: 0.98 },
  leaf: { color: 0x55794a, roughness: 0.7 },
  spruce: { color: 0x25402f, roughness: 0.95 },
  /** The fibres of an air filter. */
  filter: { color: 0xe8dcc6, roughness: 0.95 },
  /** Ice crystals on something colder than the air. */
  frost: { color: 0xf2f8ff, roughness: 0.92 },
  /** Melted frost that runs away. */
  water: { color: 0x9fd0ea, roughness: 0.08, metalness: 0.2 },
  /** The cloth of the blind that closes an open cabinet at night. */
  blind: { color: 0xe3e7e6, roughness: 0.96 },
  sage: { color: 0x8ba190, roughness: 0.95 },
  ochre: { color: 0xd09a45, roughness: 0.9 },
  navy: { color: 0x33475c, roughness: 0.92 },
  cream: { color: 0xe8dcc6, roughness: 0.95 },
  paper: { color: 0xeee7d8, roughness: 0.9 },
  /** The thin wires of trolleys. */
  chrome: { color: 0xe4e8ea, roughness: 0.14, metalness: 1 },
  tyre: { color: 0x15171a, roughness: 0.9 },
  /** The windows of cars, which nobody can look through. */
  carGlass: { color: 0x0e151b, roughness: 0.06, metalness: 0.3 },
  /** The paint of cars and lorries. */
  redPaint: { color: 0x8f2f26, roughness: 0.24, metalness: 0.35 },
  bluePaint: { color: 0x2f4f6b, roughness: 0.24, metalness: 0.45 },
  silverPaint: { color: 0xd9dcdd, roughness: 0.24, metalness: 0.35 },
  darkPaint: { color: 0x2b3033, roughness: 0.24, metalness: 0.5 },
  cardboard: { color: 0xb98f63, roughness: 0.9 },
  /** Painted sheet metal outside. Snow stays on it. */
  roofing: { color: 0x2a2f34, roughness: 0.5, metalness: 0.4 },
  sheetMetal: { color: 0x59646a, roughness: 0.42, metalness: 0.45 },
  bark: { color: 0xe9e6e0, roughness: 0.9 },
  twig: { color: 0x4a3a34, roughness: 0.95 },
  topsoil: { color: 0x4a3a34, roughness: 1 },
} satisfies Record<string, Surface>

interface TexturedSurface {
  map: string
  normal: string
  /** The size of one tile in metres. */
  metres: number
  tint: number
  brightness: number
  saturation: number
  roughness: number
  bump: number
}

const TEXTURED = {
  oak: {
    map: oakColour,
    normal: oakNormal,
    metres: 2.4,
    tint: 0xfff3e2,
    brightness: 1.75,
    saturation: 0.72,
    roughness: 0.4,
    bump: 0.3,
  },
  concrete: {
    map: concreteColour,
    normal: concreteNormal,
    metres: 3,
    tint: 0xf2f3f2,
    brightness: 1.9,
    saturation: 0.35,
    roughness: 0.75,
    bump: 0.4,
  },
  /** A smooth concrete floor. */
  screed: {
    map: concreteColour,
    normal: concreteNormal,
    metres: 4,
    tint: 0xe9edee,
    brightness: 1.7,
    saturation: 0.2,
    roughness: 0.34,
    bump: 0.18,
  },
  /** A light floor of tiles, which shines a little. */
  tile: {
    map: concreteColour,
    normal: concreteNormal,
    metres: 6,
    tint: 0xe3eaf2,
    brightness: 2.9,
    saturation: 0.08,
    roughness: 0.2,
    bump: 0.06,
  },
  /** A car park that is cleared of snow. */
  asphalt: {
    map: concreteColour,
    normal: concreteNormal,
    metres: 5,
    tint: 0x6d7278,
    brightness: 1,
    saturation: 0.1,
    roughness: 0.8,
    bump: 0.9,
  },
  /** Beams of glued wood. */
  glulam: {
    map: plankColour,
    normal: plankNormal,
    metres: 3.1,
    tint: 0xffe3bd,
    brightness: 1.5,
    saturation: 0.6,
    roughness: 0.55,
    bump: 0.25,
  },
  brick: {
    map: brickColour,
    normal: brickNormal,
    metres: 1.9,
    tint: 0xfff0dc,
    brightness: 1.1,
    saturation: 0.62,
    roughness: 0.9,
    bump: 1,
  },
  plank: {
    map: plankColour,
    normal: plankNormal,
    metres: 2.2,
    tint: 0xfff0e0,
    brightness: 1.15,
    saturation: 0.55,
    roughness: 0.6,
    bump: 0.5,
  },
  /** A smooth white wall outside. */
  plaster: {
    map: concreteColour,
    normal: concreteNormal,
    metres: 3,
    tint: 0xf6efe2,
    brightness: 2.25,
    saturation: 0.15,
    roughness: 0.92,
    bump: 0.14,
  },
  gravel: {
    map: soilColour,
    normal: soilNormal,
    metres: 1.6,
    tint: 0xd9dcdf,
    brightness: 1.9,
    saturation: 0.05,
    roughness: 0.95,
    bump: 1.1,
  },
  /** A roof of low plants, which are red in winter and green in summer. */
  sedum: {
    map: soilColour,
    normal: soilNormal,
    metres: 2.2,
    tint: 0xffffff,
    brightness: 2.1,
    saturation: 0,
    roughness: 1,
    bump: 1.2,
  },
  snow: {
    map: snowColour,
    normal: snowNormal,
    metres: 7,
    tint: 0xffffff,
    brightness: 1.77,
    saturation: 0.1,
    roughness: 0.85,
    bump: 0.3,
  },
  /** The ground outside: snow, or grass when `snowCover` is 0. */
  ground: {
    map: snowColour,
    normal: snowNormal,
    metres: 7,
    tint: 0xffffff,
    brightness: 1.77,
    saturation: 0.1,
    roughness: 0.85,
    bump: 0.3,
  },
  soil: {
    map: soilColour,
    normal: soilNormal,
    metres: 5,
    tint: 0xcfc4b8,
    brightness: 1.7,
    saturation: 0.12,
    roughness: 1,
    bump: 1.3,
  },
  rock: {
    map: rockColour,
    normal: rockNormal,
    metres: 6,
    tint: 0xc2cbd6,
    brightness: 1.6,
    saturation: 0.06,
    roughness: 0.95,
    bump: 1.6,
  },
} satisfies Record<string, TexturedSurface>

/**
 * Surfaces that give light. The strength is in the same unit as the lights in the scene, and `off`
 * is how they look without light.
 */
const LIGHTS = {
  lamp: { color: 0xffd9a8, strength: 9, off: 0x55534f },
  pendant: { color: 0xffb35c, strength: 3.2, off: 0x6e5a3e },
  /** A strip of white light in a cabinet for food. */
  strip: { color: 0xe9f6ff, strength: 3.2, off: 0x8d9497 },
  screen: { color: 0x8fc4e8, strength: 0.9, off: 0x0b0e11 },
  /** A ring on a stove that is hot. */
  hob: { color: 0xff4a1c, strength: 1.3, off: 0x17191b },
  /** A lamp outside, which is on when it is dark. */
  street: { color: 0xffc27a, strength: 9, off: 0x6b675f },
}

/** How much snow lies outside, from 0 to 1. */
export const snowCover = uniform(1)
/** How far the year has come outside, each from 0 to 1. */
export const season = {
  /** How green the grass is. */
  green: uniform(0),
  /** How many of their leaves the trees have. */
  leaves: uniform(0),
  /** How yellow those are. */
  autumn: uniform(0),
}
/** The share of the windows in the city with light in them at night. */
export const cityAwake = uniform(0.38)
/** From this height down to `HAZE_DEPTH` metres below it, the ground fades into the haze. */
export const hazeFrom = uniform(-4.8)
const HAZE_DEPTH = 8.2

/** Sets how strongly the lamps and screens in `group` shine, from 0 to 1. They start at 1. */
export function setLight(group: Object3D, level: number): void {
  group.traverse((object) => {
    object.userData['light'] = level
  })
}

/** How goods in a cabinet look because of their temperature. It stands in `userData.warmth` of their mesh. */
export interface Warmth {
  /** The colour of their temperature. */
  readonly colour: Color
  /** How much of it there is, from 0 to 1. The rest is the colour of the package. */
  share: number
}

/** Lets the glass in `group` be misted: 0 is clear, and 1 as white as it gets. */
export function setMist(group: Object3D, amount: number): void {
  group.traverse((object) => {
    object.userData['mist'] = amount
  })
}

const lightLevel = uniform(1).onObjectUpdate(
  ({ object }) => (object?.userData['light'] as number | undefined) ?? 1,
)

export type MaterialName =
  | keyof typeof SURFACES
  | keyof typeof TEXTURED
  | keyof typeof LIGHTS
  | 'glass'
  /** A pipe that is cut open on the side of the viewer, so that the water in it can be seen. */
  | 'cutCopper'
  /** The insulation around such a pipe, cut open in the same way. */
  | 'cutInsulation'
  /** A pipe of black plastic deep in the ground, cut open in the same way. */
  | 'cutPlastic'
  /** Several plain surfaces in one mesh. Only for the shapes of `mergePaint`, which have what it needs. */
  | 'painted'
  /** The same for pipes that are cut open. */
  | 'paintedCut'
  /** Clear plastic, for the doors of equipment. It veils what is behind it less than glass. */
  | 'acrylic'
  /** The glass of a cabinet for food. Mist makes it white: see `setMist`. */
  | 'caseGlass'
  /** The face of a heat recovery wheel. It needs the texture coordinates of the end of a cylinder. */
  | 'honeycomb'
  /** A small lamp with the `Color` in `userData.signal` of its mesh. */
  | 'signal'
  /** The leaves of a birch. Each has a random number from 0 to 1 as its first texture coordinate. */
  | 'birchLeaf'
  /** People in their clothes. Only for the shapes in `people/`, which have what it needs. */
  | 'person'
  /** Packages and fruit. Each has a colour of its own. Only for the shapes of `Goods`. */
  | 'goods'
  /** The same in a cabinet, whose light is on them. They take on the colour of their `Warmth`. */
  | 'chilledGoods'
  /** The same for many cabinets at once. Only for `Crowd`, which tells each package how warm it is. */
  | 'goodsFromAfar'
  /** The words of a sign. Only for the shapes of `wordsOn`, which know where their words are. */
  | 'sign'
  /** The same for a sign that gives light in the dark. */
  | 'litSign'
  /** The houses far away. Only for the shapes of `createCity`, which has what it needs. */
  | 'city'

export type Materials = Record<MaterialName, NodeMaterial>

/** These look different outside: snow lies on them, or the haze is around them. */
const OUTSIDE = ['spruce', 'bark', 'twig', 'roofing', 'sheetMetal'] as const
const NOT_PLAIN: ReadonlySet<string> = new Set([...OUTSIDE, 'topsoil', 'borehole'])

const CUT: Readonly<Partial<Record<string, Surface>>> = {
  cutCopper: { ...SURFACES.copper, roughness: 0.34 },
  cutInsulation: SURFACES.insulation,
}

/** All that are nothing but a colour, with the material that they can share. */
const PAINTS: readonly { name: string; surface: Surface; into: 'painted' | 'paintedCut' }[] = [
  ...Object.entries(CUT).flatMap(([name, surface]) =>
    surface ? [{ name, surface, into: 'paintedCut' } as const] : [],
  ),
  ...Object.entries(SURFACES)
    .filter(([name]) => !NOT_PLAIN.has(name))
    .map(([name, surface]) => ({ name, surface, into: 'painted' }) as const),
]
const PAINT_AT: ReadonlyMap<string, number> = new Map(PAINTS.map(({ name }, i) => [name, i]))

/**
 * Which material a plain one can share with others, and its number there. `undefined` for a material
 * that is more than a colour.
 */
export function paintOf(
  name: string,
): { index: number; into: 'painted' | 'paintedCut' } | undefined {
  const index = PAINT_AT.get(name)
  const paint = index === undefined ? undefined : PAINTS[index]
  return index === undefined || !paint ? undefined : { index, into: paint.into }
}

/** The plain material with this number: the other way round from `paintOf`. */
export const paintNameAt = (index: number): string | undefined => PAINTS[index]?.name

/** Metres per texture tile, for materials that need texture coordinates in metres. */
export const tileSize = (name: MaterialName): number | undefined =>
  name in TEXTURED ? TEXTURED[name as keyof typeof TEXTURED].metres : undefined

const SEE_THROUGH: ReadonlySet<MaterialName> = new Set(['glass', 'acrylic', 'caseGlass'])

export const isSeeThrough = (name: MaterialName): boolean => SEE_THROUGH.has(name)

const WITHOUT_SHADOW: ReadonlySet<MaterialName> = new Set(['signal', 'city', 'sign', 'litSign'])

export const castsShadow = (name: MaterialName): boolean =>
  !isSeeThrough(name) && !(name in LIGHTS) && !WITHOUT_SHADOW.has(name)

async function loadTile(url: string): Promise<Texture> {
  const tile = await new TextureLoader().loadAsync(url)
  tile.wrapS = tile.wrapT = RepeatWrapping
  tile.anisotropy = 8
  return tile
}

/** Lets a solid material fade. Its shader is then the same for solid and faded things. */
function canFade<T extends NodeMaterial>(material: T): T {
  material.maskNode = solidMask
  material.maskShadowNode = shadowMask
  material.outputNode = dimmable
  return material
}

const SNOW = vec3(0.86, 0.89, 0.94)

/** Where snow lies on something flat, from 0 to 1. The last of it lies in patches. */
const lyingSnow = Fn(() => {
  const at = positionWorld
  const rough = mx_noise_float(at.mul(0.7))
    .mul(0.33)
    .add(mx_noise_float(at.mul(3.1)).mul(0.13))
  return smoothstep(0, 0.4, snowCover.mul(1.4).sub(rough.add(0.5)))
})

/** Snow on what looks up, with a ragged edge. */
const snowOnTop = Fn(() => {
  const at = positionWorld
  const ragged = sin(at.x.mul(9.1).add(at.y.mul(7))).mul(sin(at.z.mul(8.3).sub(at.y.mul(5))))
  return smoothstep(0.5, 0.85, normalWorld.y.add(ragged.mul(0.13))).mul(snowCover)
})

/** How much of something deep in the ground the haze hides, from 0 to 1. */
export const hiddenInDepth = smoothstep(0, HAZE_DEPTH, hazeFrom.sub(positionWorld.y))

/** What is deep in the ground fades into the haze, as if there was no end to it. */
function fadeInDepth(material: NodeMaterial): void {
  const { rgb, a } = dimmable
  const hidden = skyBehind().mul(dimmed.oneMinus())
  material.outputNode = vec4(mix(rgb, hidden, hiddenInDepth), a)
}

const DEEP: ReadonlySet<string> = new Set(['topsoil', 'soil', 'rock'])

async function createTextured(name: string, surface: TexturedSurface): Promise<NodeMaterial> {
  const [map, normal] = await Promise.all([loadTile(surface.map), loadTile(surface.normal)])
  map.colorSpace = SRGBColorSpace
  const material = canFade(new MeshStandardNodeMaterial({ roughness: surface.roughness }))
  // Uniforms keep the shader the same for all of these materials, so that it is made only once.
  const tint = uniform(new Color(surface.tint).multiplyScalar(surface.brightness))
  const bump = uniform(surface.bump)
  const texel = texture(map).rgb
  const coloured = mix(vec3(luminance(texel)), texel, uniform(surface.saturation)).mul(tint)
  // More light than what falls on a surface cannot leave it.
  const bright = min(coloured, vec3(0.95))
  const grey = luminance(texel)
  const patches = mx_noise_float(positionWorld.mul(0.9)).mul(0.5).add(0.5)
  if (name === 'ground') {
    const grass = mix(vec3(0.2, 0.18, 0.09), vec3(0.13, 0.2, 0.055), season.green)
    const blades = grass.mul(texel.r.add(0.55)).mul(patches.mul(0.35).add(0.82))
    material.colorNode = mix(blades, bright, lyingSnow())
  } else if (name === 'sedum') {
    const plants = mix(
      vec3(0.25, 0.1, 0.06),
      vec3(0.2, 0.27, 0.075),
      clamp(season.green.mul(0.9).add(patches.mul(0.7)).sub(0.25), 0, 1),
    )
    material.colorNode = mix(plants.mul(grey.mul(2).add(0.45)), SNOW, lyingSnow())
  } else if (name === 'gravel') {
    material.colorNode = mix(bright, SNOW, lyingSnow())
  } else {
    material.colorNode = bright
  }
  if (DEEP.has(name)) fadeInDepth(material)
  material.normalNode = normalMap(texture(normal), vec2(bump, bump))
  return material
}

/** The opacity is a uniform, so that all kinds of glass share one shader. */
function createGlass(opacity: number): NodeMaterial {
  const glass = new MeshStandardNodeMaterial({
    color: 0xcfe0e6,
    roughness: 0.04,
    transparent: true,
    depthWrite: false,
  })
  glass.maskNode = belowCut
  glass.opacityNode = uniform(opacity).mul(faded.oneMinus())
  return glass
}

/** How much of what is behind it clear glass hides, and the same with all the mist that fits on it. */
const [CLEAR, MISTED] = [0.05, 0.85]

/** Clear glass that turns white where water from the air lies on it, a little more in some places. */
function createCaseGlass(): NodeMaterial {
  const glass = new MeshStandardNodeMaterial({
    transparent: true,
    depthWrite: false,
    side: DoubleSide,
  })
  const mist = uniform(0).onObjectUpdate(
    ({ object }) => (object?.userData['mist'] as number | undefined) ?? 0,
  )
  const patches = mx_noise_float(positionWorld.mul(5)).mul(0.5).add(0.5)
  const white = clamp(mist.mul(1.3).sub(patches.mul(mist.oneMinus()).mul(0.3)), 0, 1)
  glass.maskNode = belowCut
  glass.colorNode = mix(color(0xcfe0e6), color(0xf4f9fc), white)
  glass.roughnessNode = mix(float(0.04), float(0.9), white)
  glass.opacityNode = mix(float(CLEAR), float(MISTED), white).mul(faded.oneMinus())
  return glass
}

/** Thin strips of metal, flat and folded in turn, rolled up to a wheel that air can pass through. */
function drawHoneycomb(): CanvasTexture {
  const size = 1024
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = size
  const context = canvas.getContext('2d')
  if (!context) throw new Error('This computer cannot draw the wheel')
  const middle = size / 2
  const layer = 11
  context.fillStyle = '#6f787d'
  context.fillRect(0, 0, size, size)
  for (let radius = layer; radius < middle + layer; radius += layer) {
    context.strokeStyle = '#394045'
    context.lineWidth = 3
    context.beginPath()
    context.arc(middle, middle, radius, 0, Math.PI * 2)
    context.stroke()
    const folds = Math.round(radius * 0.52)
    context.strokeStyle = '#e4eaed'
    context.lineWidth = 1.8
    context.beginPath()
    for (let i = 0; i <= folds * 8; i++) {
      const angle = (i / (folds * 8)) * Math.PI * 2
      const at = radius + layer / 2 + Math.sin(angle * folds) * layer * 0.36
      context.lineTo(middle + Math.cos(angle) * at, middle + Math.sin(angle) * at)
    }
    context.stroke()
  }
  const drawing = new CanvasTexture(canvas)
  drawing.colorSpace = SRGBColorSpace
  drawing.anisotropy = 16
  return drawing
}

function createHoneycomb(): NodeMaterial {
  const material = canFade(new MeshStandardNodeMaterial({ roughness: 0.42, metalness: 0.75 }))
  const drawing = drawHoneycomb()
  material.colorNode = texture(drawing).rgb
  material.normalNode = bumpMap(texture(drawing).r, float(0.6))
  return material
}

/** Looks up the paint of each corner of the shape. */
function withPaint<T extends MeshStandardNodeMaterial>(material: T): T {
  const colours = uniformArray(PAINTS.map(({ surface }) => new Color(surface.color)))
  const finishes = uniformArray(
    PAINTS.map(({ surface: { roughness, metalness = 0 } }) => new Vector2(roughness, metalness)),
  )
  const index = int(attribute<'float'>('paint', 'float').add(0.5))
  const finish = varying(finishes.element(index)) as unknown as Node<'vec2'>
  material.colorNode = varying(colours.element(index)) as unknown as Node<'vec3'>
  material.roughnessNode = finish.x
  material.metalnessNode = finish.y
  return material
}

/**
 * Looks up the colour of each part of a person in their outfit. Everyone has the same material, so
 * that all who do the same are drawn in one go.
 */
function createPerson(): NodeMaterial {
  const material = canFade(new MeshStandardNodeMaterial({ roughness: 0.9 }))
  const colours = uniformArray(
    OUTFITS.flatMap((outfit) => PARTS.map((part) => new Color(outfit[part]))),
  )
  const [outfit, part] = [
    attribute<'float'>('outfit', 'float'),
    attribute<'float'>('part', 'float'),
  ]
  const index = int(outfit.mul(PARTS.length).add(part).add(0.5))
  material.colorNode = varying(colours.element(index)) as unknown as Node<'vec3'>
  return material
}

/** How much of the light of the strips comes back from the goods under them. */
const LIT_BY_STRIPS = 0.12

/**
 * All packages have one material, so that those of one shape are drawn in one go. The colour of each
 * comes with it, and `band` says whether it has a light band around it, where a name would be.
 */
function createGoods(chilled?: 'of one cabinet' | 'of many cabinets'): NodeMaterial {
  const material = canFade(new MeshStandardNodeMaterial({ roughness: 0.5 }))
  const own = attribute<'vec3'>('tint', 'vec3')
  const at = varying(positionGeometry) as unknown as Node<'vec3'>
  const [tint, band] = [varying(own), varying(attribute<'float'>('band', 'float'))]
  const isInBand = step(0.3, at.y)
    .mul(step(at.y, 0.62))
    .mul(band as unknown as Node<'float'>)
  const plain = tint as unknown as Node<'vec3'>
  const packed = mix(plain, mix(plain, vec3(0.86, 0.83, 0.76), 0.55), isInBand)
  if (!chilled) {
    material.colorNode = packed
    return material
  }
  if (chilled === 'of many cabinets') {
    const warmth = varying(attribute<'vec4'>('warmth', 'vec4')) as unknown as Node<'vec4'>
    const lit = varying(attribute<'float'>('lit', 'float')) as unknown as Node<'float'>
    const seen = mix(packed, warmth.xyz, warmth.w)
    material.colorNode = seen
    material.emissiveNode = seen.mul(lit).mul(LIT_BY_STRIPS)
    return material
  }
  const warmthOf = (object: Object3D | null | undefined) =>
    object?.userData['warmth'] as Warmth | undefined
  const colour = uniform(new Color()).onObjectUpdate(
    ({ object }) => warmthOf(object)?.colour ?? DARK,
  )
  const share = uniform(0).onObjectUpdate(({ object }) => warmthOf(object)?.share ?? 0)
  const shown = mix(packed, colour, share)
  material.colorNode = shown
  // The strips above them are no lights of the scene, which would cost far too much.
  material.emissiveNode = shown.mul(lightLevel).mul(LIT_BY_STRIPS)
  return material
}

function createSign(isLit: boolean): NodeMaterial {
  const words = texture(wordsTexture()).rgb
  if (!isLit) {
    const material = canFade(new MeshStandardNodeMaterial({ roughness: 0.6 }))
    material.colorNode = words
    return material
  }
  const material = canFade(new MeshBasicNodeMaterial())
  // Letters without a board, in the warm light of the design.
  material.maskNode = solidMask.and(luminance(words).greaterThan(0.3))
  material.colorNode = vec3(1, 0.62, 0.42).mul(mix(0.75, 2.2, lightLevel))
  return material
}

const DARK = new Color(0)

/** From wherever it is seen, only the far half of the pipe is there, with a bit of its sides. */
function createCut(surface?: Surface, isThere: Node<'bool'> = bool(true)): NodeMaterial {
  const plain = new MeshStandardNodeMaterial({ ...surface, side: DoubleSide })
  const material = canFade(surface ? plain : withPaint(plain))
  const facing = transformNormalToView(normalLocal).normalize().dot(positionViewDirection)
  material.maskNode = solidMask.and(facing.lessThan(0.45)).and(isThere)
  return material
}

/** One material for lamps of all colours, so that a lamp that changes needs no new shader. */
function createSignal(): NodeMaterial {
  const material = canFade(new MeshBasicNodeMaterial())
  const colour = uniform(new Color()).onObjectUpdate(
    ({ object }) => (object?.userData['signal'] as Color | undefined) ?? DARK,
  )
  material.colorNode = colour.mul(0.6)
  return material
}

/** The folded edges between the sheets of a metal wall or roof. They go up the wall or the slope. */
function seams(): Node<'float'> {
  const at = positionWorld
  const along = normalWorld.x.abs().greaterThan(0.7).select(at.z, at.x)
  const place = fract(along.div(0.52))
  const [dark, light] = [smoothstep(0.06, 0.02, place), smoothstep(0.94, 0.98, place)]
  return float(1).sub(dark.mul(0.45)).add(light.mul(0.35))
}

function createBirchLeaf(): NodeMaterial {
  const material = canFade(new MeshStandardNodeMaterial({ roughness: 0.75, side: DoubleSide }))
  const random = uv().x
  const summer = mix(vec3(0.16, 0.27, 0.06), vec3(0.26, 0.37, 0.1), random)
  const autumn = mix(vec3(0.62, 0.36, 0.05), vec3(0.75, 0.52, 0.08), random)
  material.colorNode = mix(summer, autumn, season.autumn)
  const isThere = fract(random.mul(7.31)).lessThan(season.leaves)
  material.maskNode = solidMask.and(isThere)
  material.maskShadowNode = isThere
  return material
}

/**
 * Houses in the haze, with light in some of their windows at night. The attribute `house` has the
 * width, height and depth, and a random number, which is below zero for a roof without windows.
 */
function createCity(): NodeMaterial {
  const material = new MeshBasicNodeMaterial()
  const house = attribute<'vec4'>('house', 'vec4')
  const middle = modelWorldMatrix.mul(vec4(0, 0, 0, 1)).xyz
  const own = modelWorldMatrix.mul(vec4(positionLocal, 1)).xyz
  // What stands between the user and the building would only be in the way.
  const isInTheWay = distance(own.xz, cameraPosition.xz).lessThan(
    distance(middle.xz, cameraPosition.xz),
  )
  material.positionNode = isInTheWay.select(vec3(0, -1e4, 0), positionLocal)

  const size = varying(house) as unknown as Node<'vec4'>
  // Not quite the same on the whole house otherwise, which the windows would show.
  const seed = size.w.mul(512).round().div(512)
  const face = varying(normalGeometry) as unknown as Node<'vec3'>
  const at = varying(positionGeometry.mul(house.xyz)) as unknown as Node<'vec3'>
  const along = face.x.abs().greaterThan(0.5).select(at.z, at.x)
  const windows = vec2(along, at.y).div(vec2(2.2, 3))
  const [cell, inside] = [floor(windows), fract(windows)]
  // Windows smaller than a pixel turn into an even tone, or they would flicker.
  const blur = clamp(fwidth(windows), 0.02, 0.5)
  const edge = (value: Node<'float'>, soft: Node<'float'>, from: number, to: number) =>
    smoothstep(soft.negate().add(from), soft.add(from), value).mul(
      smoothstep(soft.add(to), soft.negate().add(to), value),
    )
  const hasWindows = step(0, seed).mul(step(face.y.abs(), 0.5))
  const pane = edge(inside.x, blur.x, 0.3, 0.7)
    .mul(edge(inside.y, blur.y, 0.25, 0.75))
    .mul(hasWindows)

  const height = positionWorld.y
  const away = distance(positionWorld.xz, middle.xz)
  const haze = smoothstep(60, 240, away).mul(0.62).add(0.26)
  const facingSun = max(normalWorld.dot(vec3(farSun.towards)), 0)
  const light = daytime
    .mul(0.46)
    .add(0.1)
    .add(farSun.colour.mul(facingSun.mul(0.42)))
  const plaster = mix(vec3(0.46, 0.33, 0.25), vec3(0.6, 0.53, 0.42), seed.abs())
  const wall = mix(plaster, vec3(0.84, 0.88, 0.95), step(0.35, face.y).mul(snowCover))
  const shown = wall.mul(light).mul(pane.mul(-0.4).add(1))
  const number = fract(sin(cell.add(seed.mul(91)).dot(vec2(41.3, 289.1))).mul(45758.5))
  const isLit = step(cityAwake.oneMinus(), number)
  const lit = mix(vec3(1, 0.6, 0.27), vec3(0.95, 0.8, 0.55), fract(number.mul(57)))
    .mul(pane.mul(isLit).mul(daytime.oneMinus()).mul(1.15))
    .mul(haze.mul(-0.5).add(1))
  const behind = skyBehind()
  // The houses have no feet: the haze lies between them and the building.
  const risen = smoothstep(-6, 9, height)
  material.colorNode = mix(behind, mix(shown, behind, haze).add(lit), risen)
  material.outputNode = dimmable
  return material
}

/** The material library. Load it once and share it, because each material costs a shader. */
export async function loadMaterials(): Promise<Materials> {
  const plain = Object.entries(SURFACES).map(([name, surface]) => [
    name,
    canFade(new MeshStandardNodeMaterial(surface)),
  ])

  const outside = OUTSIDE.map((name) => {
    const material = canFade(new MeshStandardNodeMaterial(SURFACES[name]))
    const plain = color(SURFACES[name].color)
    const dry = name === 'sheetMetal' ? plain.mul(seams()) : plain
    material.colorNode = mix(dry, vec3(0.93, 0.95, 0.98), snowOnTop())
    return [name, material]
  })
  const topsoil = canFade(new MeshStandardNodeMaterial(SURFACES.topsoil))
  fadeInDepth(topsoil)
  // They lie in front of the rock, which has the right colour there already.
  const isNear = stipple.greaterThan(hiddenInDepth)
  const borehole = canFade(new MeshStandardNodeMaterial(SURFACES.borehole))
  borehole.maskNode = solidMask.and(isNear)
  const cutPlastic = createCut({ color: 0x1d2225, roughness: 0.5 }, isNear)

  const textured = await Promise.all(
    Object.entries(TEXTURED).map(async ([name, surface]) => [
      name,
      await createTextured(name, surface),
    ]),
  )

  const lights = Object.entries(LIGHTS).map(([name, light]) => {
    const material = canFade(new MeshBasicNodeMaterial())
    material.colorNode = mix(color(light.off), color(light.color).mul(light.strength), lightLevel)
    return [name, material]
  })

  return Object.fromEntries([
    ...plain,
    ...textured,
    ...lights,
    ['glass', createGlass(0.13)],
    ['acrylic', createGlass(0.05)],
    ['caseGlass', createCaseGlass()],
    ...Object.entries(CUT).map(([name, surface]) => [name, createCut(surface)]),
    ['painted', canFade(withPaint(new MeshStandardNodeMaterial()))],
    ['paintedCut', createCut()],
    ['honeycomb', createHoneycomb()],
    ['signal', createSignal()],
    ...outside,
    ['topsoil', topsoil],
    ['borehole', borehole],
    ['cutPlastic', cutPlastic],
    ['birchLeaf', createBirchLeaf()],
    ['person', createPerson()],
    ['goods', createGoods()],
    ['chilledGoods', createGoods('of one cabinet')],
    ['goodsFromAfar', createGoods('of many cabinets')],
    ['sign', createSign(false)],
    ['litSign', createSign(true)],
    ['city', createCity()],
  ]) as Materials
}

import {
  CanvasTexture,
  Color,
  type ColorRepresentation,
  MeshBasicNodeMaterial,
  DoubleSide,
  MeshStandardNodeMaterial,
  type NodeMaterial,
  type Object3D,
  RepeatWrapping,
  SRGBColorSpace,
  type Texture,
  TextureLoader,
} from 'three/webgpu'
import {
  bumpMap,
  color,
  float,
  luminance,
  min,
  mix,
  normalLocal,
  normalMap,
  normalWorld,
  positionViewDirection,
  positionWorld,
  sin,
  smoothstep,
  texture,
  transformNormalToView,
  uniform,
  vec2,
  vec3,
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
import { belowCut, dimmable, faded, shadowMask, solidMask } from './fade'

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
  insulation: { color: 0xd3d7d8, roughness: 0.35, metalness: 0.6 },
  foam: { color: 0x1c1f22, roughness: 0.95 },
  red: { color: 0xb23a2b, roughness: 0.42 },
  blue: { color: 0x2c5f96, roughness: 0.42 },
  green: { color: 0x3c6e5b, roughness: 0.5 },
  rust: { color: 0xa4563a, roughness: 0.92 },
  felt: { color: 0x878d90, roughness: 0.98 },
  leaf: { color: 0x55794a, roughness: 0.7 },
  spruce: { color: 0x25402f, roughness: 0.95 },
  /** The fibres of an air filter. */
  filter: { color: 0xe8dcc6, roughness: 0.95 },
  sage: { color: 0x8ba190, roughness: 0.95 },
  ochre: { color: 0xd09a45, roughness: 0.9 },
  navy: { color: 0x33475c, roughness: 0.92 },
  cream: { color: 0xe8dcc6, roughness: 0.95 },
  paper: { color: 0xeee7d8, roughness: 0.9 },
  skin: { color: 0xd9a98a, roughness: 0.8 },
  brownHair: { color: 0x3a2a20, roughness: 0.95 },
  fairHair: { color: 0xc9a15f, roughness: 0.95 },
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
  screen: { color: 0x8fc4e8, strength: 0.9, off: 0x0b0e11 },
}

/** How much snow lies on the ground, from 0 to 1. */
export const snowCover = uniform(1)

/** Sets how strongly the lamps and screens in `group` shine, from 0 to 1. They start at 1. */
export function setLight(group: Object3D, level: number): void {
  group.traverse((object) => {
    object.userData['light'] = level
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
  /** Clear plastic, for the doors of equipment. It veils what is behind it less than glass. */
  | 'acrylic'
  /** The face of a heat recovery wheel. It needs the texture coordinates of the end of a cylinder. */
  | 'honeycomb'
  /** A small lamp with the `Color` in `userData.signal` of its mesh. */
  | 'signal'

export type Materials = Record<MaterialName, NodeMaterial>

/** Metres per texture tile, for materials that need texture coordinates in metres. */
export const tileSize = (name: MaterialName): number | undefined =>
  name in TEXTURED ? TEXTURED[name as keyof typeof TEXTURED].metres : undefined

export const isSeeThrough = (name: MaterialName): boolean => name === 'glass' || name === 'acrylic'

export const castsShadow = (name: MaterialName): boolean =>
  !isSeeThrough(name) && !(name in LIGHTS) && name !== 'signal'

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
  const grass = vec3(0.17, 0.2, 0.09).mul(texel.r.add(0.6))
  material.colorNode = name === 'ground' ? mix(grass, bright, snowCover) : bright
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

const DARK = new Color(0)

/** From wherever it is seen, only the far half of the pipe is there, with a bit of its sides. */
function createCut(surface: Surface): NodeMaterial {
  const material = canFade(new MeshStandardNodeMaterial({ ...surface, side: DoubleSide }))
  const facing = transformNormalToView(normalLocal).normalize().dot(positionViewDirection)
  material.maskNode = solidMask.and(facing.lessThan(0.45))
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

/** The material library. Load it once and share it, because each material costs a shader. */
export async function loadMaterials(): Promise<Materials> {
  const plain = Object.entries(SURFACES).map(([name, surface]) => [
    name,
    canFade(new MeshStandardNodeMaterial(surface)),
  ])

  const spruce = canFade(new MeshStandardNodeMaterial(SURFACES.spruce))
  // Snow stays on what looks up, with a ragged edge.
  const at = positionWorld
  const ragged = sin(at.x.mul(9.1).add(at.y.mul(7))).mul(sin(at.z.mul(8.3).sub(at.y.mul(5))))
  const snowy = smoothstep(0.5, 0.85, normalWorld.y.add(ragged.mul(0.13))).mul(snowCover)
  spruce.colorNode = mix(color(SURFACES.spruce.color), vec3(0.93, 0.95, 0.98), snowy)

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
    ['cutCopper', createCut({ ...SURFACES.copper, roughness: 0.34 })],
    ['cutInsulation', createCut(SURFACES.insulation)],
    ['honeycomb', createHoneycomb()],
    ['signal', createSignal()],
    ['spruce', spruce],
  ]) as Materials
}

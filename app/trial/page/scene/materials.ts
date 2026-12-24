import {
  Color,
  MeshBasicNodeMaterial,
  MeshPhysicalNodeMaterial,
  MeshStandardNodeMaterial,
  type NodeMaterial,
  RepeatWrapping,
  SRGBColorSpace,
  type Texture,
  TextureLoader,
} from 'three/webgpu'
import { color, luminance, mix, normalMap, texture, vec2, vec3 } from 'three/tsl'
import brickColour from '../textures/brick-colour.jpg'
import brickNormal from '../textures/brick-normal.jpg'
import concreteColour from '../textures/concrete-colour.jpg'
import concreteNormal from '../textures/concrete-normal.jpg'

interface Surface {
  color: number
  roughness: number
  metalness?: number
}

/** Colours and roughness from the 3D design. */
const SURFACES = {
  white: { color: 0xf4f4f2, roughness: 0.45 },
  dark: { color: 0x23282d, roughness: 0.5 },
  black: { color: 0x101316, roughness: 0.4 },
  frame: { color: 0x2a2f34, roughness: 0.4, metalness: 0.7 },
  steel: { color: 0xc4c9cc, roughness: 0.28, metalness: 0.95 },
  galvanised: { color: 0xb9c0c4, roughness: 0.4, metalness: 0.9 },
  aluminium: { color: 0xdfe3e5, roughness: 0.26, metalness: 0.9 },
  copper: { color: 0xd98a5b, roughness: 0.24, metalness: 1 },
  brass: { color: 0xd8b25e, roughness: 0.3, metalness: 1 },
  casing: { color: 0xe9edee, roughness: 0.36, metalness: 0.1 },
  insulation: { color: 0xc3c9cb, roughness: 0.38, metalness: 0.6 },
  red: { color: 0xb23a2b, roughness: 0.3 },
  blue: { color: 0x2c5f96, roughness: 0.32 },
  green: { color: 0x3c6e5b, roughness: 0.38 },
} satisfies Record<string, Surface>

/** Surfaces with a texture. `metres` is the size of one tile. */
const TEXTURED = {
  floor: {
    map: concreteColour,
    normal: concreteNormal,
    metres: 4,
    tint: new Color(0xc6d4e2).multiplyScalar(0.72),
    saturation: 0.2,
    roughness: 0.26,
    bump: 0.15,
  },
  concrete: {
    map: concreteColour,
    normal: concreteNormal,
    metres: 3,
    tint: new Color(0xc3d0de).multiplyScalar(0.85),
    saturation: 0.15,
    roughness: 0.8,
    bump: 0.5,
  },
  brick: {
    map: brickColour,
    normal: brickNormal,
    metres: 1.9,
    tint: new Color(0xb4c4d8).multiplyScalar(0.62),
    saturation: 0.22,
    roughness: 0.88,
    bump: 1,
  },
}

/** Surfaces that give light. The strength is in the same unit as the lamps in the room. */
const LIGHTS = {
  lamp: { color: 0xffd9a8, strength: 7 },
  dusk: { color: 0x5f8fd8, strength: 2.4 },
  screen: { color: 0x8fc4e8, strength: 1.1 },
  ledGreen: { color: 0x35ff8a, strength: 3 },
}

export type MaterialName =
  keyof typeof SURFACES | keyof typeof TEXTURED | keyof typeof LIGHTS | 'glass'

export type Materials = Record<MaterialName, NodeMaterial>

/** Metres per texture tile, for materials that need texture coordinates in metres. */
export const tileSize = (name: MaterialName): number | undefined =>
  name in TEXTURED ? TEXTURED[name as keyof typeof TEXTURED].metres : undefined

export const castsShadow = (name: MaterialName): boolean => name !== 'glass' && !(name in LIGHTS)

async function loadTile(url: string): Promise<Texture> {
  const tile = await new TextureLoader().loadAsync(url)
  tile.wrapS = tile.wrapT = RepeatWrapping
  tile.anisotropy = 8
  return tile
}

export async function createMaterials(): Promise<Materials> {
  const plain = Object.entries(SURFACES).map(([name, surface]) => [
    name,
    new MeshStandardNodeMaterial(surface),
  ])

  const textured = await Promise.all(
    Object.entries(TEXTURED).map(async ([name, surface]) => {
      const [map, normal] = await Promise.all([loadTile(surface.map), loadTile(surface.normal)])
      map.colorSpace = SRGBColorSpace
      const material = new MeshStandardNodeMaterial({ roughness: surface.roughness })
      const texel = texture(map).rgb
      material.colorNode = mix(vec3(luminance(texel)), texel, surface.saturation).mul(
        vec3(surface.tint.r, surface.tint.g, surface.tint.b),
      )
      material.normalNode = normalMap(texture(normal), vec2(surface.bump, surface.bump))
      return [name, material] as const
    }),
  )

  const lights = Object.entries(LIGHTS).map(([name, light]) => {
    const material = new MeshBasicNodeMaterial()
    material.colorNode = color(light.color).mul(light.strength)
    return [name, material] as const
  })

  const glass = new MeshPhysicalNodeMaterial({
    color: 0xdff1f7,
    roughness: 0.06,
    transparent: true,
    opacity: 0.16,
    depthWrite: false,
  })

  return Object.fromEntries([...plain, ...textured, ...lights, ['glass', glass]]) as Materials
}

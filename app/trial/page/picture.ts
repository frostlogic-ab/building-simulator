import {
  AgXToneMapping,
  HalfFloatType,
  NearestFilter,
  type Node,
  type PerspectiveCamera,
  RenderPipeline,
  RGBAFormat,
  RGFormat,
  type Scene,
  SRGBColorSpace,
  UnsignedByteType,
  type WebGPURenderer,
} from 'three/webgpu'
import {
  builtinIndirectDiffuseContext,
  builtinIndirectSpecularContext,
  float,
  fract,
  luminance,
  metalness,
  mix,
  mrt,
  normalView,
  packNormalToOctahedral,
  pass,
  renderOutput,
  roughness,
  rtt,
  sample,
  screenCoordinate,
  screenUV,
  sin,
  step,
  uniform,
  unpackOctahedralToNormal,
  vec2,
  vec3,
  vec4,
  velocity,
  velocityViewZ,
} from 'three/tsl'
import { bloom } from 'three/addons/tsl/display/BloomNode.js'
import { dof } from 'three/addons/tsl/display/DepthOfFieldNode.js'
import { reprojectedBeauty } from 'three/addons/tsl/display/ReprojectedBeautyNode.js'
import { ssgi } from 'three/addons/tsl/display/SSGINode.js'
import { ssr } from 'three/addons/tsl/display/SSRNode.js'
import { traa } from 'three/addons/tsl/display/TRAANode.js'

/** Live is for smooth use, Film for export at any speed. */
export type Quality = 'live' | 'film'

const QUALITY = {
  live: { indirectScale: 0.5, slices: 1, steps: 8, reflectionScale: 0.5, reflectionQuality: 0.3 },
  film: { indirectScale: 1, slices: 3, steps: 12, reflectionScale: 1, reflectionQuality: 0.8 },
}

/** Rougher surfaces than this get their reflections from the indirect light only. */
const ROUGHEST_MIRROR = 0.45

export interface Picture {
  setQuality: (quality: Quality) => void
  /** Draws one frame. `focus` is the distance to what should be sharp, in metres. */
  draw: (focus: number) => void
}

/**
 * How a frame is made: shapes and movement first, then indirect light and reflections traced in
 * the previous frame, then the lit room, and last smoothing, depth of field, glow and colour.
 */
export function createPicture(
  renderer: WebGPURenderer,
  scene: Scene,
  camera: PerspectiveCamera,
): Picture {
  renderer.toneMapping = AgXToneMapping
  renderer.toneMappingExposure = 1.1

  const shapes = pass(scene, camera)
  shapes.transparent = false
  shapes.setMRT(
    mrt({
      output: packNormalToOctahedral(normalView),
      surface: vec2(metalness, roughness),
      velocity: vec3(velocity, velocityViewZ),
    }),
  )
  const normalTexture = shapes.getTexture('output')
  normalTexture.type = HalfFloatType
  normalTexture.format = RGFormat
  normalTexture.minFilter = normalTexture.magFilter = NearestFilter
  const surfaceTexture = shapes.getTexture('surface')
  surfaceTexture.type = UnsignedByteType
  surfaceTexture.format = RGFormat
  const velocityTexture = shapes.getTexture('velocity')
  velocityTexture.type = HalfFloatType
  velocityTexture.format = RGBAFormat

  const packedNormal = shapes.getTextureNode('output')
  const normal = sample((at) => unpackOctahedralToNormal(packedNormal.sample(at).rg))
  const depth = shapes.getTextureNode('depth')
  const surface = shapes.getTextureNode('surface')

  const room = pass(scene, camera)
  const previousRoom = rtt(reprojectedBeauty(room, shapes))

  const indirect = ssgi(previousRoom, depth, normal, camera)
  indirect.radius.value = 3
  indirect.thickness.value = 0.35
  indirect.giIntensity.value = 5
  indirect.aoIntensity.value = 1.3

  const mirrorLike = step(surface.g, ROUGHEST_MIRROR)
  const reflections = ssr(previousRoom, depth, normal, {
    camera,
    metalnessNode: mirrorLike,
    roughnessNode: surface.g,
  })
  reflections.maxDistance.value = 6
  reflections.thickness.value = 0.12

  const bounced = vec4(
    indirect.getGINode().sample(screenUV).rgb.mul(Math.PI),
    indirect.getAONode().sample(screenUV).r.oneMinus(),
  )
  room.contextNode = builtinIndirectDiffuseContext(
    bounced,
    builtinIndirectSpecularContext(reflections.getTextureNode().sample(screenUV)),
  )

  const smooth = traa(
    room.getTextureNode('output'),
    depth,
    shapes.getTextureNode('velocity'),
    camera,
  )
  const focusDistance = uniform(4)
  const blurSize = uniform(2)
  // The types leave out that this node has a colour, like any other.
  const focused = dof(
    smooth,
    shapes.getViewZNode(),
    focusDistance,
    4.5,
    blurSize,
  ) as unknown as Node<'vec4'>
  const glowing = focused.add(bloom(focused, 0.3, 0.6, 1.1))

  const frame = uniform(0)
  const pipeline = new RenderPipeline(renderer)
  pipeline.outputColorTransform = false
  pipeline.outputNode = grade(renderOutput(glowing, AgXToneMapping, SRGBColorSpace).rgb, frame)

  return {
    setQuality: (quality) => {
      const level = QUALITY[quality]
      indirect.resolutionScale = level.indirectScale
      indirect.sliceCount.value = level.slices
      indirect.stepCount.value = level.steps
      reflections.resolutionScale = level.reflectionScale
      reflections.quality.value = level.reflectionQuality
    },
    draw: (focus) => {
      focusDistance.value = focus
      blurSize.value = (4.5 * renderer.domElement.height) / 1080
      frame.value = (frame.value + 1) % 600
      pipeline.render()
    },
  }
}

/** Contrast, a darker edge and a little grain, as in the 3D design. */
function grade(colour: Node<'vec3'>, frame: Node<'float'>) {
  const contrast = mix(colour, colour.mul(colour).mul(float(3).sub(colour.mul(2))), 0.45)
  const saturated = mix(vec3(luminance(contrast)), contrast, 1.06)
  const fromCentre = screenUV.sub(0.5)
  const darkerEdge = float(1).sub(fromCentre.dot(fromCentre).mul(0.5))
  const grain = fract(
    sin(screenCoordinate.xy.add(frame.mul(7.13)).dot(vec2(12.9898, 78.233))).mul(43758.5453),
  )
    .sub(0.5)
    .mul(0.012)
  return vec4(saturated.mul(darkerEdge).add(grain), 1)
}

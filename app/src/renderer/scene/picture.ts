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
  type TextureNode,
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
  textureSize,
  uniform,
  unpackOctahedralToNormal,
  vec2,
  vec3,
  vec4,
  velocity,
  velocityViewZ,
} from 'three/tsl'
import { bloom } from 'three/addons/tsl/display/BloomNode.js'
import { reprojectedBeauty } from 'three/addons/tsl/display/ReprojectedBeautyNode.js'
import { ssgi } from 'three/addons/tsl/display/SSGINode.js'
import { ssr } from 'three/addons/tsl/display/SSRNode.js'
import { traa } from 'three/addons/tsl/display/TRAANode.js'
import { fadeFrame } from './fade'

/** Rougher surfaces than this get their reflections from the indirect light only. */
const ROUGHEST_MIRROR = 0.45

/**
 * How a frame is made, as chosen in docs/trials/3d-trial.md: shapes and movement first, then
 * indirect light with ambient occlusion and reflections traced in the previous frame, then the lit
 * scene, and last smoothing, glow and colour. Gives a function that draws one frame.
 */
export function createPicture(
  renderer: WebGPURenderer,
  scene: Scene,
  camera: PerspectiveCamera,
): (exposure: number) => void {
  renderer.toneMapping = AgXToneMapping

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

  const lit = pass(scene, camera)
  const previous = rtt(reprojectedBeauty(lit, shapes))

  const indirect = ssgi(previous, depth, normal, camera)
  indirect.resolutionScale = 0.5
  indirect.sliceCount.value = 1
  indirect.stepCount.value = 8
  indirect.radius.value = 3
  indirect.thickness.value = 0.35
  indirect.giIntensity.value = 5
  indirect.aoIntensity.value = 1.3

  const mirrorLike = step(surface.g, ROUGHEST_MIRROR)
  const reflections = ssr(previous, depth, normal, {
    camera,
    metalnessNode: mirrorLike,
    roughnessNode: surface.g,
  })
  reflections.resolutionScale = 0.5
  reflections.quality.value = 0.3
  reflections.maxDistance.value = 6
  reflections.thickness.value = 0.12

  // The tracing is much noisier in WebGL, more than the smoothing over time can take away.
  const read = 'isWebGPUBackend' in renderer.backend ? readOne : readBlock
  const bounced = vec4(
    read(indirect.getGINode() as unknown as TextureNode).rgb.mul(Math.PI),
    read(indirect.getAONode() as unknown as TextureNode).r.oneMinus(),
  )
  lit.contextNode = builtinIndirectDiffuseContext(
    bounced,
    builtinIndirectSpecularContext(reflections.getTextureNode().sample(screenUV)),
  )

  const smooth = traa(
    lit.getTextureNode('output'),
    depth,
    shapes.getTextureNode('velocity'),
    camera,
  ) as unknown as Node<'vec4'>
  const glowing = smooth.add(bloom(smooth, 0.34, 0.65, 1.15))

  const frame = uniform(0)
  const pipeline = new RenderPipeline(renderer)
  pipeline.outputColorTransform = false
  pipeline.outputNode = grade(renderOutput(glowing, AgXToneMapping, SRGBColorSpace).rgb, frame)

  return (exposure) => {
    renderer.toneMappingExposure = exposure
    frame.value = (frame.value + 1) % 600
    fadeFrame.value = frame.value % 64
    pipeline.render()
  }
}

const readOne = (picture: TextureNode): Node<'vec4'> => picture.sample(screenUV)

/** The mean of 4 by 4 pixels. The pattern of the noise repeats after that many. */
function readBlock(picture: TextureNode): Node<'vec4'> {
  const pixel = vec2(1).div(vec2(textureSize(picture)))
  const at = (x: number, y: number) => picture.sample(screenUV.add(pixel.mul(vec2(x, y))))
  // Each read is between four pixels, so it gives their mean.
  return at(-1, -1).add(at(1, -1), at(-1, 1), at(1, 1)).div(4)
}

/** Contrast, a darker edge and a little grain, as in the 3D design. */
function grade(colour: Node<'vec3'>, frame: Node<'float'>) {
  const contrast = mix(colour, colour.mul(colour).mul(float(3).sub(colour.mul(2))), 0.52)
  const saturated = mix(vec3(luminance(contrast)), contrast, 1.06)
  const fromCentre = screenUV.sub(0.5)
  const darkerEdge = float(1).sub(fromCentre.dot(fromCentre).mul(0.55))
  const grain = fract(
    sin(screenCoordinate.xy.add(frame.mul(7.13)).dot(vec2(12.9898, 78.233))).mul(43758.5453),
  )
    .sub(0.5)
    .mul(0.012)
  return vec4(saturated.mul(darkerEdge).add(grain), 1)
}

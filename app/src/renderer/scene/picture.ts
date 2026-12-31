import {
  AgXToneMapping,
  HalfFloatType,
  NearestFilter,
  type Node,
  type PassNode,
  type PerspectiveCamera,
  RenderPipeline,
  type RenderTarget,
  RGBAFormat,
  RGFormat,
  type Scene,
  SRGBColorSpace,
  type TextureNode,
  UnsignedByteType,
  type Vector2,
  type WebGPURenderer,
} from 'three/webgpu'
import {
  builtinIndirectDiffuseContext,
  builtinIndirectSpecularContext,
  context,
  float,
  fract,
  luminance,
  max,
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
  sRGBTransferOETF,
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
import { dof } from 'three/addons/tsl/display/DepthOfFieldNode.js'
import { reprojectedBeauty } from 'three/addons/tsl/display/ReprojectedBeautyNode.js'
import { ssgi } from 'three/addons/tsl/display/SSGINode.js'
import { ssr } from 'three/addons/tsl/display/SSRNode.js'
import { traa } from 'three/addons/tsl/display/TRAANode.js'
import { fadeFrame } from './fade'

/** What is sharp in the picture. */
export interface Focus {
  /** How far away that is, in metres. */
  distance: number
  /** How blurred the rest is, from 0 to 1. */
  blur: number
}

/** Live is for smooth use, and Film for a video, which may take any time to draw. */
export type Quality = 'live' | 'film'

/**
 * How well each part of the light is traced. `samples` is how many pictures make one frame. In each,
 * the camera is moved by a part of a pixel and the light is traced in other directions.
 */
const QUALITY = {
  live: {
    samples: 1,
    indirectScale: 0.5,
    slices: 1,
    steps: 8,
    reflectionScale: 0.5,
    reflectionQuality: 0.3,
    lensScale: 0.5,
  },
  film: {
    samples: 8,
    indirectScale: 1,
    slices: 2,
    steps: 12,
    reflectionScale: 1,
    reflectionQuality: 0.8,
    lensScale: 1,
  },
} as const

export interface Picture {
  setQuality: (quality: Quality) => void
  /** Draws one frame. Without a `focus`, everything is sharp. */
  draw: (exposure: number, focus: Focus | null) => void
  /** The depth of the solid things in the frame, for what is drawn over it. */
  depth: Node<'float'>
}

/** The size of the blur, in pixels of a picture that is 1080 high. */
const MOST_BLUR = 4

/** After so many frames, Three.js traces the indirect light in the same directions again. */
const LIGHT_REPEATS = 12

/** Rougher surfaces than this get their reflections from the indirect light only. */
const ROUGHEST_MIRROR = 0.45

/**
 * How a frame is made, as chosen in docs/trials/3d-trial.md: shapes and movement first, then
 * indirect light with ambient occlusion and reflections traced in the previous frame, then the lit
 * scene, and last smoothing, glow and colour.
 *
 * What is in `overlay` is drawn over that with exactly the colours that its materials have, so that
 * a legend can say what they mean. The light of the day and the exposure do not change them.
 */
export function createPicture(
  renderer: WebGPURenderer,
  scene: Scene,
  overlay: Scene,
  camera: PerspectiveCamera,
): Picture {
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
  reflections.maxDistance.value = 6
  reflections.thickness.value = 0.12

  // The tracing is much noisier in WebGL, more than the smoothing over time can take away.
  const read = 'isWebGPUBackend' in renderer.backend ? readOne : readBlock
  const bounced = vec4(
    read(indirect.getGINode() as unknown as TextureNode).rgb.mul(Math.PI),
    read(indirect.getAONode() as unknown as TextureNode).r.oneMinus(),
  )
  const mirrored = builtinIndirectSpecularContext(reflections.getTextureNode().sample(screenUV))
  lit.contextNode = context(builtinIndirectDiffuseContext(bounced, mirrored), SAME_PLACES)
  shapes.contextNode = context(SAME_PLACES)
  if ('isWebGPUBackend' in renderer.backend) startWithDepthOf(shapes, lit, renderer)

  const smooth = traa(
    lit.getTextureNode('output'),
    depth,
    shapes.getTextureNode('velocity'),
    camera,
  ) as unknown as Node<'vec4'>
  const [hasFocus, focusDistance, focusRange, blurSize] = [
    uniform(0),
    uniform(10),
    uniform(5),
    uniform(2),
  ]
  const lens = dof(smooth, shapes.getViewZNode(), focusDistance, focusRange, blurSize)
  // It is in the picture from the start, because another shader would freeze the first shot. While
  // everything is sharp it has nothing to do, and then costs nothing. The same goes for all samples
  // of a frame but the last one.
  const blurFrame = lens.updateBefore.bind(lens)
  let isLastSample = true
  lens.updateBefore = (nodeFrame) => {
    if (hasFocus.value > 0 && isLastSample) blurFrame(nodeFrame)
  }
  const setLensScale = blurAtScale(lens)
  // The types leave out that this node has a colour, like any other.
  const focused = mix(smooth, lens as unknown as Node<'vec4'>, hasFocus)
  const glowing = focused.add(bloom(focused, 0.34, 0.65, 1.15))

  // The smoothing moves the camera a little in each frame. What is not smoothed needs one of its own.
  const steady = camera.clone()
  const over = pass(overlay, steady, { samples: 4 }).getTextureNode('output')

  const frame = uniform(0)
  const pipeline = new RenderPipeline(renderer)
  pipeline.outputColorTransform = false
  const graded = grade(renderOutput(glowing, AgXToneMapping, SRGBColorSpace).rgb, frame)
  const colour = vec3(sRGBTransferOETF(over.rgb.div(max(over.a, 1e-4))) as unknown as Node<'vec3'>)
  pipeline.outputNode = vec4(mix(graded, colour, over.a), 1)

  let samples = 1
  const setQuality = (quality: Quality) => {
    const level = QUALITY[quality]
    samples = level.samples
    indirect.resolutionScale = level.indirectScale
    indirect.sliceCount.value = level.slices
    indirect.stepCount.value = level.steps
    reflections.resolutionScale = level.reflectionScale
    reflections.quality.value = level.reflectionQuality
    setLensScale(level.lensScale)
    // The grain, the small moves of the camera and the directions of the light begin again, so that a
    // film that is exported twice has the same ones.
    frame.value = 0
    while (renderer.info.frame % LIGHT_REPEATS !== 0) renderer.updateFrame(0)
    ;(smooth as unknown as Smoothing)._jitterIndex = 0
  }
  setQuality('live')

  const draw = (exposure: number, focus: Focus | null) => {
    hasFocus.value = focus && focus.blur > 0 ? 1 : 0
    if (focus) {
      focusDistance.value = focus.distance
      // What is far away may differ more in distance and still be sharp.
      focusRange.value = 1.5 + focus.distance * 0.9
      // The blur is as large in every size of the picture.
      blurSize.value = (focus.blur * MOST_BLUR * renderer.domElement.height) / 1080
    }
    steady.copy(camera, false)
    renderer.toneMappingExposure = exposure
    for (let sample = 1; sample <= samples; sample++) {
      // The smoothing over time puts them together. Nothing moves in between.
      if (sample > 1) renderer.updateFrame(0)
      isLastSample = sample === samples
      frame.value = (frame.value + 1) % 600
      fadeFrame.value = frame.value % 64
      pipeline.render()
    }
  }
  return { setQuality, draw, depth: depth.sample(screenUV).r }
}

/** What Three.js keeps to itself of its smoothing: which of its small moves comes next. */
interface Smoothing {
  _jitterIndex: number
}

/** What Three.js keeps to itself of its lens. The version is pinned, so it cannot change unseen. */
interface LensTargets {
  setSize: (width: number, height: number) => void
  _invSize: { value: Vector2 }
  _CoCRT: RenderTarget
  _compositeRT: RenderTarget
  _CoCBlurredRT: RenderTarget
  _blur64RT: RenderTarget
  _blur16NearRT: RenderTarget
  _blur16FarRT: RenderTarget
}

/**
 * Lets the blur of the lens be drawn at another share of the resolution than half of it, where the
 * edges of what is out of focus are coarse.
 */
function blurAtScale(lens: ReturnType<typeof dof>): (scale: number) => void {
  const targets = lens as unknown as LensTargets
  let scale = 0.5
  targets.setSize = (width, height) => {
    targets._invSize.value.set(1 / width, 1 / height)
    for (const target of [targets._CoCRT, targets._compositeRT]) target.setSize(width, height)
    const blurred = [
      targets._CoCBlurredRT,
      targets._blur64RT,
      targets._blur16NearRT,
      targets._blur16FarRT,
    ]
    for (const target of blurred) {
      target.setSize(Math.round(width * scale), Math.round(height * scale))
    }
  }
  return (wanted) => {
    scale = wanted
  }
}

/** Two passes with this put each corner at exactly the same place, though their shaders are not the same. */
const SAME_PLACES = { invariant: true }

/**
 * Lets the pass `lit` begin with the depths that `shapes` has found in the same frame, instead of with
 * none. Light is then only worked out for what is seen, and not for what something else hides later.
 */
function startWithDepthOf(shapes: PassNode, lit: PassNode, renderer: WebGPURenderer): void {
  lit.autoClearDepth = false
  const drawLit = lit.updateBefore.bind(lit)
  lit.updateBefore = (nodeFrame) => {
    const { depthTexture: found, width, height } = shapes.renderTarget
    lit.renderTarget.setSize(width, height)
    const { depthTexture } = lit.renderTarget
    if (found && depthTexture) renderer.copyTextureToTexture(found, depthTexture)
    return drawLit(nodeFrame)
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
  return saturated.mul(darkerEdge).add(grain)
}

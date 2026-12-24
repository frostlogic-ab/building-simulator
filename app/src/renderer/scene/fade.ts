import {
  EdgesGeometry,
  LineBasicNodeMaterial,
  LineSegments,
  Mesh,
  MeshBasicNodeMaterial,
  type Object3D,
} from 'three/webgpu'
import {
  bool,
  color,
  interleavedGradientNoise,
  mix,
  normalView,
  output,
  positionViewDirection,
  screenCoordinate,
  uniform,
  vec4,
} from 'three/tsl'

export type Look = 'solid' | 'glass'

const SECONDS = 0.45

/** Things on this layer are not in the picture, but still cast their shadow. */
export const SHADOW_ONLY = 1

const fadeOf = (object: Object3D | null | undefined): number =>
  (object?.userData['fade'] as number | undefined) ?? 0

/** How far the thing that is drawn has faded: 0 is solid, 1 is glass. */
export const faded = uniform(0).onObjectUpdate(({ object }) => fadeOf(object))

/**
 * How far what is drawn is dimmed, for example what is around a building while one of its systems
 * is looked at: 0 not at all, 1 black. It goes for the group and everything in it.
 */
const dimmed = uniform(0).onObjectUpdate(
  ({ object }) => (object?.userData['dim'] as number | undefined) ?? 0,
)

/** The light that leaves a surface, less what `setDim` has taken away. */
export const dimmable = vec4(output.rgb.mul(dimmed.oneMinus()), output.a)

export function setDim(group: Object3D, amount: number): void {
  group.traverse((object) => {
    object.userData['dim'] = amount
  })
}

/** Counts the frames, so that the pattern of a fade is another one each time. */
export const fadeFrame = uniform(0)

/**
 * Leaves out more and more pixels as a thing fades. The smoothing over time turns that into an
 * even fade. Every solid material has this from the start, because a material that changes to
 * transparent needs a new shader, and making one freezes the picture.
 */
export const solidMask = interleavedGradientNoise(
  screenCoordinate.xy.add(fadeFrame.mul(5.588238)),
).greaterThanEqual(faded)

/** Glass lets the light through, but fading is only a way to look: the shadow stays. */
export const shadowMask = bool(true)

/** How much of the glass is left out, from 0 to 1. The solid thing does not change. */
const faint = uniform(0).onObjectUpdate(
  ({ object }) => (object?.userData['faint'] as number | undefined) ?? 0,
)

/** Makes the glass of the group fainter, so that it does not hide what matters. */
export function setFaint(group: Object3D, amount: number): void {
  group.traverse((object) => {
    object.userData['faint'] = amount
  })
}

const facing = normalView.dot(positionViewDirection).abs().oneMinus()

const glass = new MeshBasicNodeMaterial({ transparent: true, depthWrite: false, fog: false })
glass.colorNode = mix(color(0x3a5468), color(0xa9cfe4), facing.pow(2))
glass.opacityNode = facing.pow(3).mul(0.3).add(0.05).mul(faded).mul(faint.oneMinus())

const outline = new LineBasicNodeMaterial({ transparent: true, depthWrite: false, fog: false })
outline.colorNode = color(0xb9dcf0)
outline.opacityNode = faded.mul(0.35).mul(faint.oneMinus())

interface Part {
  solid: Mesh
  /** The glass, and its edges if it has any. */
  twins: Object3D[]
  edges: EdgesGeometry | null
  /** 0 is solid, 1 is glass. */
  amount: number
  target: number
}

/**
 * Fades groups to glass and back. Each solid mesh gets a twin of glass with bright edges, which is
 * there from the start and only shown when it is needed.
 */
export class Fades {
  private readonly parts = new Map<Mesh, Part>()

  /** With `instantly`, for example because the user wants less motion, fades take no time. */
  constructor(private readonly instantly: () => boolean) {}

  /** Gets everything in the group ready to fade. */
  prepare(group: Object3D): void {
    for (const solid of this.solidsIn(group)) {
      if (this.parts.has(solid)) continue
      const twins: Object3D[] = [new Mesh(solid.geometry, glass)]
      // Something round has no edges, and an empty shape cannot be drawn.
      const sharp = new EdgesGeometry(solid.geometry, 30)
      const edges = sharp.getAttribute('position').count > 0 ? sharp : null
      if (edges) twins.push(new LineSegments(edges, outline))
      for (const twin of twins) {
        twin.visible = false
        twin.renderOrder = 1
        twin.userData['twin'] = true
        // Clicks are for the solid one.
        twin.raycast = () => undefined
        solid.add(twin)
      }
      this.parts.set(solid, { solid, twins, edges, amount: 0, target: 0 })
    }
  }

  /** Starts to fade everything in the group. It can be turned around at any time. */
  fade(group: Object3D, look: Look): void {
    for (const part of this.partsOf(group)) part.target = look === 'glass' ? 1 : 0
  }

  /** Starts to fade everything in the group to glass, except what is in one of `kept`. */
  fadeAllBut(kept: Iterable<Object3D>, group: Object3D): void {
    this.fade(group, 'glass')
    for (const object of kept) this.fade(object, 'solid')
  }

  /** Gives everything in the group its look at once. */
  set(group: Object3D, look: Look): void {
    this.fade(group, look)
    this.finish(group)
  }

  /** Lets everything in the group arrive at once at what it fades to. */
  finish(group: Object3D): void {
    for (const part of this.partsOf(group)) {
      part.amount = part.target
      show(part, part.amount)
    }
  }

  tick(seconds: number): void {
    const step = this.instantly() ? 1 : seconds / SECONDS
    for (const part of this.parts.values()) {
      if (part.amount === part.target) continue
      const left = part.target - part.amount
      part.amount = Math.abs(left) <= step ? part.target : part.amount + Math.sign(left) * step
      show(part, part.amount)
    }
  }

  /** Runs `action` while everything is solid, for example to take a picture of the light. */
  whileSolid(action: () => void): void {
    const inGlass = [...this.parts.values()].filter((part) => part.amount > 0)
    for (const part of inGlass) show(part, 0)
    action()
    for (const part of inGlass) show(part, part.amount)
  }

  /** Runs `action` while all glass is in the picture, so that its shaders are made. */
  whileAllShown(action: () => void): void {
    for (const { twins } of this.parts.values()) for (const twin of twins) twin.visible = true
    action()
    for (const part of this.parts.values()) show(part, part.amount)
  }

  /** Lets go of everything in the group, which is then solid again. */
  forget(group: Object3D): void {
    for (const solid of this.solidsIn(group)) {
      const part = this.parts.get(solid)
      if (!part) continue
      show(part, 0)
      solid.remove(...part.twins)
      part.edges?.dispose()
      this.parts.delete(solid)
    }
  }

  private partsOf(group: Object3D): Part[] {
    this.prepare(group)
    return this.solidsIn(group).flatMap((solid) => this.parts.get(solid) ?? [])
  }

  private solidsIn(group: Object3D): Mesh[] {
    const solids: Mesh[] = []
    group.traverse((object) => {
      if (object instanceof Mesh && !object.userData['twin']) solids.push(object as Mesh)
    })
    return solids
  }
}

function show({ solid, twins }: Part, amount: number): void {
  for (const object of [solid, ...twins]) object.userData['fade'] = amount
  for (const twin of twins) twin.visible = amount > 0
  // Drawing a mesh of which no pixel is left would only cost time.
  solid.layers.set(amount === 1 ? SHADOW_ONLY : 0)
}

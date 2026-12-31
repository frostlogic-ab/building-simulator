import {
  EdgesGeometry,
  InstancedMesh,
  LineBasicNodeMaterial,
  LineSegments,
  Mesh,
  MeshBasicNodeMaterial,
  type Object3D,
  type PerspectiveCamera,
  Sphere,
} from 'three/webgpu'
import {
  bool,
  color,
  interleavedGradientNoise,
  mix,
  normalView,
  output,
  positionViewDirection,
  positionWorld,
  screenCoordinate,
  uniform,
  vec4,
} from 'three/tsl'

/** `gone` fades as `glass` does, but leaves nothing in the picture except the shadow. */
export type Look = 'solid' | 'glass' | 'gone'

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
export const dimmed = uniform(0).onObjectUpdate(
  ({ object }) => (object?.userData['dim'] as number | undefined) ?? 0,
)

/** The light that leaves a surface, less what `setDim` has taken away. */
export const dimmable = vec4(output.rgb.mul(dimmed.oneMinus()), output.a)

export function setDim(group: Object3D, amount: number): void {
  group.traverse((object) => {
    object.userData['dim'] = amount
  })
}

/** Nothing is as high as this. */
const UNCUT = 1e5
let cutAt = UNCUT

const cut = uniform(UNCUT).onObjectUpdate(({ object }) =>
  object?.userData['uncut'] === true ? UNCUT : cutAt,
)

/** Leaves out what is above the height where the building is cut open. */
export const belowCut = positionWorld.y.lessThanEqual(cut)

/** Keeps the group whole when the building is cut open, for example the trees around it. */
export function keepUncut(group: Object3D): void {
  group.traverse((object) => {
    object.userData['uncut'] = true
  })
}

/** Counts the frames, so that the pattern of a fade is another one each time. */
export const fadeFrame = uniform(0)

/**
 * Leaves out more and more pixels as a thing fades. The smoothing over time turns that into an
 * even fade. Every solid material has this from the start, because a material that changes to
 * transparent needs a new shader, and making one freezes the picture.
 */
export const solidMask = interleavedGradientNoise(screenCoordinate.xy.add(fadeFrame.mul(5.588238)))
  .greaterThanEqual(faded)
  .and(belowCut)

/** Fading and cutting are only ways to look: the light inside stays as it is. */
export const shadowMask = bool(true)

/** How much of the glass is left out, from 0 to 1. The solid thing does not change. */
const faint = uniform(0).onObjectUpdate(
  ({ object }) => (object?.userData['faint'] as number | undefined) ?? 0,
)

/** For what is around the thin cables of the electricity: the pulses in them must be the brightest. */
export const AROUND_CABLES = 0.86

/** Makes the glass of the group fainter, so that it does not hide what matters. */
export function setFaint(group: Object3D, amount: number): void {
  group.traverse((object) => {
    object.userData['faint'] = amount
  })
}

const facing = normalView.dot(positionViewDirection).abs().oneMinus()

const glass = new MeshBasicNodeMaterial({ transparent: true, depthWrite: false, fog: false })
glass.maskNode = belowCut
glass.colorNode = mix(color(0x3a5468), color(0xa9cfe4), facing.pow(2))
glass.opacityNode = facing.pow(3).mul(0.3).add(0.05).mul(faded).mul(faint.oneMinus())

const outline = new LineBasicNodeMaterial({ transparent: true, depthWrite: false, fog: false })
outline.maskNode = belowCut
outline.colorNode = color(0xb9dcf0)
outline.opacityNode = faded.mul(0.35).mul(faint.oneMinus())

interface Part {
  solid: Mesh
  /** The glass, and its edges if it has any. */
  twins: Object3D[]
  edges: EdgesGeometry | null
  /** 0 is solid, 1 is glass or gone. */
  amount: number
  target: number
  /** How much of the glass is there: 1 for `glass`, 0 for `gone`. */
  veil: number
  veilTarget: number
  /** Whether it is left out of the picture, whatever its look. */
  isHidden: boolean
  /** Whether it is too small in the picture to be seen. */
  isTiny: boolean
  /** Whether it is drawn together with others now, by the mesh that `join` has given. */
  isJoined: boolean
  /** The space around it in the building. It is found when it is first asked for. */
  around: Sphere | null
}

/**
 * Fades groups to glass and back. Each solid mesh gets a twin of glass with bright edges, which is
 * there from the start and only shown when it is needed.
 */
export class Fades {
  private readonly parts = new Map<Mesh, Part>()
  private joined: { one: Mesh; parts: readonly Part[] }[] = []

  /** With `instantly`, for example because the user wants less motion, fades take no time. */
  constructor(private readonly instantly: () => boolean) {}

  /** Gets everything in the group ready to fade. What is outside never fades. */
  prepare(group: Object3D): void {
    for (const solid of this.solidsIn(group)) {
      if (this.parts.has(solid) || solid.userData['uncut'] === true) continue
      const twins: Object3D[] = [glassOf(solid)]
      const edges = edgesOf(solid)
      if (edges) twins.push(new LineSegments(edges, outline))
      for (const twin of twins) {
        twin.visible = false
        twin.renderOrder = 1
        twin.userData['twin'] = true
        // Clicks are for the solid one.
        twin.raycast = () => undefined
        // It is always where the solid one is.
        twin.updateMatrix()
        twin.matrixAutoUpdate = false
        solid.add(twin)
      }
      this.parts.set(solid, { solid, twins, edges, ...SOLID })
    }
  }

  /**
   * Draws `meshes` as `one`, which looks like all of them, for as long as each of them is solid and in
   * the picture. That takes far less time. As soon as one begins to fade, they are themselves again.
   */
  join(one: Mesh, meshes: readonly Mesh[]): void {
    const parts = meshes.flatMap((mesh) => this.parts.get(mesh) ?? [])
    one.visible = false
    this.joined.push({ one, parts })
  }

  /** Starts to fade everything in the group. It can be turned around at any time. */
  fade(group: Object3D, look: Look): void {
    for (const part of this.partsOf(group)) {
      part.target = look === 'solid' ? 0 : 1
      if (look !== 'solid') part.veilTarget = look === 'glass' ? 1 : 0
      if (part.amount === 0) part.veil = part.veilTarget
    }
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
      part.veil = part.veilTarget
      show(part, part.amount)
    }
  }

  tick(seconds: number): void {
    const step = this.instantly() ? 1 : seconds / SECONDS
    for (const part of this.parts.values()) {
      if (part.amount === part.target && part.veil === part.veilTarget) continue
      part.amount = towards(part.amount, part.target, step)
      part.veil = towards(part.veil, part.veilTarget, step)
      show(part, part.amount)
    }
    this.drawTogether()
  }

  private drawTogether(): void {
    for (const { one, parts } of this.joined) {
      const isJoined = parts.every(
        ({ amount, target, isHidden }) => amount === 0 && target === 0 && !isHidden,
      )
      if (isJoined === one.visible) continue
      one.visible = isJoined
      for (const part of parts) {
        part.isJoined = isJoined
        // The renderer then passes by it, with the glass in it.
        part.solid.visible = !isJoined
        show(part, part.amount)
      }
    }
  }

  /**
   * Leaves out what is smaller than some pixels in a picture of this height, such as the handle of a
   * breaker when the whole building is seen. There are hundreds of such parts, and each costs time. With
   * `keepsSolid`, only glass is left out.
   */
  leaveOutTiny(camera: PerspectiveCamera, height: number, keepsSolid = false): void {
    const pixels = height / (2 * Math.tan((camera.fov * Math.PI) / 360))
    for (const part of this.parts.values()) {
      if (part.isJoined || part.solid instanceof InstancedMesh) continue
      part.around ??= sphereAround(part.solid)
      const { center, radius } = part.around
      const away = Math.max(0.01, center.distanceTo(camera.position) - radius)
      const [below, from] =
        part.amount === 0 ? [TINY_SOLID_BELOW, SOLID_SEEN_FROM] : [TINY_BELOW, SEEN_FROM]
      const isKept = keepsSolid && part.amount === 0
      const isTiny = !isKept && (radius * pixels) / away < (part.isTiny ? from : below)
      if (isTiny === part.isTiny) continue
      part.isTiny = isTiny
      show(part, part.amount)
    }
  }

  /** Leaves everything above this height out of the picture. `null` leaves out nothing. */
  cutAbove(height: number | null): void {
    cutAt = height ?? UNCUT
  }

  /**
   * Leaves the group out of the picture at once, or puts it back. It costs nothing then, and still
   * throws its shadow.
   */
  setHidden(group: Object3D, isHidden: boolean): void {
    for (const part of this.partsOf(group)) {
      if (part.isHidden === isHidden) continue
      part.isHidden = isHidden
      show(part, part.amount)
    }
  }

  /** Runs `action` while everything is solid and nothing is cut, for example to take a picture of the light. */
  whileSolid(action: () => void): void {
    const changed = [...this.parts.values()].filter((part) => part.amount > 0 || part.isHidden)
    const before = cutAt
    cutAt = UNCUT
    for (const part of changed) show({ ...part, isHidden: false }, 0)
    action()
    cutAt = before
    for (const part of changed) show(part, part.amount)
  }

  /** Runs `action` while all glass is in the picture, so that its shaders are made. */
  whileAllShown(action: () => void): void {
    for (const part of this.parts.values()) {
      show({ ...part, isTiny: false }, part.amount)
      if (part.isJoined) part.solid.visible = true
      for (const twin of part.twins) twin.visible = true
    }
    const hidden = this.joined.filter(({ one }) => !one.visible)
    for (const { one } of hidden) one.visible = true
    action()
    for (const { one } of hidden) one.visible = false
    for (const part of this.parts.values()) {
      if (part.isJoined) part.solid.visible = false
      show(part, part.amount)
    }
  }

  /** Lets go of everything in the group, which is then solid again. */
  forget(group: Object3D): void {
    const gone = new Set(this.solidsIn(group))
    this.joined = this.joined.filter(({ parts }) => !parts.some(({ solid }) => gone.has(solid)))
    for (const solid of gone) {
      const part = this.parts.get(solid)
      if (!part) continue
      if (part.isJoined) solid.visible = true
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

const SOLID = {
  amount: 0,
  target: 0,
  veil: 1,
  veilTarget: 1,
  isHidden: false,
  isTiny: false,
  isJoined: false,
  around: null,
} as const

function towards(value: number, target: number, step: number): number {
  const left = target - value
  return Math.abs(left) <= step ? target : value + Math.sign(left) * step
}

function glassOf(solid: Mesh): Mesh {
  if (!(solid instanceof InstancedMesh)) return new Mesh(solid.geometry, glass)
  const twin = new InstancedMesh(solid.geometry, glass, solid.count)
  twin.instanceMatrix = solid.instanceMatrix
  return twin
}

/** Something round has no edges, and an empty shape cannot be drawn. Neither can lines many times. */
function edgesOf(solid: Mesh): EdgesGeometry | null {
  if (solid instanceof InstancedMesh) return null
  const sharp = new EdgesGeometry(solid.geometry, 30)
  return sharp.getAttribute('position').count > 0 ? sharp : null
}

/** In pixels from the middle to the edge. The two differ, so that nothing blinks between them. */
export const [TINY_BELOW, SEEN_FROM] = [2.5, 3.5] as const
/** The same for what is solid, which can be seen when it is smaller. */
export const [TINY_SOLID_BELOW, SOLID_SEEN_FROM] = [1.5, 2] as const

function sphereAround(solid: Mesh): Sphere {
  if (!solid.geometry.boundingSphere) solid.geometry.computeBoundingSphere()
  solid.updateWorldMatrix(true, false)
  return (solid.geometry.boundingSphere ?? new Sphere()).clone().applyMatrix4(solid.matrixWorld)
}

function show({ solid, twins, veil, isHidden, isTiny }: Part, amount: number): void {
  solid.userData['fade'] = amount
  for (const twin of twins) {
    twin.userData['fade'] = amount * veil
    twin.visible = !isHidden && !isTiny && amount * veil > 0
  }
  // Drawing a mesh of which no pixel is left would only cost time.
  solid.layers.set(isHidden || isTiny || amount === 1 ? SHADOW_ONLY : 0)
}

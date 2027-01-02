import {
  Box3,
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
import { clustersOf, detailsOf } from './details'
import { SHADOW_ONLY, Together } from './together'

export { SHADOW_ONLY } from './together'

/** `gone` fades as `glass` does, but leaves nothing in the picture except the shadow. */
export type Look = 'solid' | 'glass' | 'gone'

const SECONDS = 0.45
/** How long parts wait before they are drawn together again, so that this is not done in each frame. */
const PAUSE = 0.3

const faintOf = (object: Object3D): number => (object.userData['faint'] as number | undefined) ?? 0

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

/** A number from 0 to 1 for each pixel, which is another one in each frame. */
export const stipple = interleavedGradientNoise(screenCoordinate.xy.add(fadeFrame.mul(5.588238)))

/**
 * Leaves out more and more pixels as a thing fades. The smoothing over time turns that into an
 * even fade. Every solid material has this from the start, because a material that changes to
 * transparent needs a new shader, and making one freezes the picture.
 */
export const solidMask = stipple.greaterThanEqual(faded).and(belowCut)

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

/** How a part looks that does not fade now, if it is in the picture. */
type Settled = 'solid' | 'glass' | null

/** Parts that can be drawn together. */
interface Joined {
  parts: readonly Part[]
  together: Together
  /** How long it is since the last change, in seconds. */
  waited: number
}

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
  /** As what it is drawn together with others now. `null` when it is drawn by itself. */
  joinedAs: Settled
  /** The space around it in the building. It is found when it is first asked for. */
  around: Sphere | null
  /** The space around each cluster of its details in the building. They are found when first asked for. */
  clusters: readonly Box3[] | null
  /** Which of them are too small in the picture to be seen. */
  lacks: boolean[]
  /** Which of them it is drawn without now. */
  drawnWithout: readonly boolean[]
}

/**
 * Fades groups to glass and back. Each solid mesh gets a twin of glass with bright edges, which is
 * there from the start and only shown when it is needed.
 */
export class Fades {
  private readonly parts = new Map<Mesh, Part>()
  private joined: Joined[] = []
  private isShowingAll = false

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
      this.parts.set(solid, { solid, twins, edges, lacks: [], ...SOLID })
    }
  }

  /**
   * Draws those of `meshes` together that do not fade, which takes far less time than one by one. `one`
   * looks like all of them, with their shapes in the same order, and stands on the stage. A mesh that
   * begins to fade is drawn by itself until it has arrived.
   */
  join(one: Mesh, meshes: readonly Mesh[]): void {
    const parts = meshes.map((mesh) => this.parts.get(mesh))
    if (!parts.every((part) => part !== undefined)) throw new Error('A mesh cannot fade yet')
    const edges = parts.map((part) => part.edges)
    const together = new Together(one, meshes, edges, { glass, outline })
    one.parent?.add(...together.added)
    this.joined.push({ parts, together, waited: PAUSE })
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
    this.drawTogether(seconds)
  }

  /** With `atOnce`, nothing waits. */
  private drawTogether(seconds: number, atOnce = false): void {
    if (this.isShowingAll) return
    let isBusy = false
    for (const joined of this.joined) {
      const { parts, together } = joined
      joined.waited += seconds
      const inGlass = parts.find((part) => settled(part) === 'glass')
      const faint = inGlass ? faintOf(inGlass.solid) : 0
      together.faint = faint
      const looks = parts.map((part): Settled => {
        const look = settled(part)
        // All glass that is drawn together is as faint. What is too small to be seen is left out.
        const isOther = look === 'glass' && (part.isTiny || faintOf(part.solid) !== faint)
        return isOther ? null : look
      })
      // What fades or disappears has to go at once. Nobody sees whether the others come together.
      const mustChange = parts.some(({ joinedAs, isTiny }, i) => {
        return joinedAs !== null && joinedAs !== looks[i] && !(joinedAs === 'glass' && isTiny)
      })
      const canChange = atOnce || (!isBusy && joined.waited >= PAUSE && !parts.some(isFading))
      const isAsDrawn = ({ joinedAs, lacks, drawnWithout }: Part, i: number) =>
        joinedAs === looks[i] &&
        (joinedAs === null || lacks.every((it, k) => it === (drawnWithout[k] ?? false)))
      if (!mustChange && (!canChange || parts.every(isAsDrawn))) continue
      isBusy = true
      joined.waited = 0
      parts.forEach((part, i) => {
        const look = looks[i] ?? null
        part.drawnWithout = [...part.lacks]
        if (part.joinedAs === look) return
        part.joinedAs = look
        // The renderer then passes by it, with the glass in it.
        part.solid.visible = look === null
      })
      const those = (look: Settled) => looks.flatMap((it, i) => (it === look ? [i] : []))
      together.draw(those('solid'), those('glass'), (i, k) => parts[i]?.drawnWithout[k] === true)
    }
  }

  /**
   * Leaves out what is smaller than some pixels in a picture of this height, such as the handle of a
   * breaker when the whole building is seen. There are hundreds of such parts, and each costs time. What
   * is drawn together loses its details in the same way. With `keepsSolid`, only glass is left out.
   */
  leaveOutTiny(camera: PerspectiveCamera, height: number, keepsSolid = false): void {
    const pixels = height / (2 * Math.tan((camera.fov * Math.PI) / 360))
    for (const part of this.parts.values()) {
      if (part.joinedAs !== null) {
        const details = detailsOf(part.solid.geometry)
        part.clusters ??= clustersAround(part.solid)
        part.clusters.forEach((around, k) => {
          const far = Math.max(0.01, around.distanceToPoint(camera.position))
          const least = part.lacks[k] === true ? SOLID_SEEN_FROM : TINY_SOLID_BELOW
          part.lacks[k] = !keepsSolid && ((details?.size ?? 0) * pixels) / far < least
        })
      }
      if (part.joinedAs === 'solid' || part.solid instanceof InstancedMesh) continue
      part.around ??= sphereAround(part.solid)
      const { center, radius } = part.around
      const away = Math.max(0.01, center.distanceTo(camera.position) - radius)
      const [below, from] =
        part.amount > 0
          ? [TINY_BELOW, SEEN_FROM]
          : tellsState(part.solid)
            ? [TINY_SOLID_BELOW, SOLID_SEEN_FROM]
            : [TINY_ALONE_BELOW, ALONE_SEEN_FROM]
      const isKept = keepsSolid && part.amount === 0
      const isTiny = !isKept && (radius * pixels) / away < (part.isTiny ? from : below)
      if (isTiny === part.isTiny) continue
      part.isTiny = isTiny
      show(part, part.amount)
    }
    // Every picture of a film counts, also the first one.
    if (keepsSolid) this.drawTogether(0, true)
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
    for (const { together } of this.joined) together.showSolid()
    action()
    cutAt = before
    for (const { together } of this.joined) together.show()
    for (const part of changed) show(part, part.amount)
  }

  /** Runs `action` while all glass is in the picture, so that its shaders are made. */
  whileAllShown(action: () => void): void {
    this.isShowingAll = true
    for (const part of this.parts.values()) {
      show({ ...part, isTiny: false }, part.amount)
      if (part.joinedAs !== null) part.solid.visible = true
      for (const twin of part.twins) twin.visible = true
    }
    for (const { together } of this.joined) together.showAll()
    action()
    for (const { together } of this.joined) together.show()
    for (const part of this.parts.values()) {
      if (part.joinedAs !== null) part.solid.visible = false
      show(part, part.amount)
    }
    this.isShowingAll = false
  }

  /** Lets go of everything in the group, which is then solid again. */
  forget(group: Object3D): void {
    const gone = new Set(this.solidsIn(group))
    this.joined = this.joined.filter(({ parts, together }) => {
      const isGone = parts.some(({ solid }) => gone.has(solid))
      if (!isGone) return true
      together.dispose()
      for (const part of parts) {
        if (part.joinedAs !== null) part.solid.visible = true
        part.joinedAs = null
      }
      return false
    })
    for (const solid of gone) {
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

const SOLID = {
  amount: 0,
  target: 0,
  veil: 1,
  veilTarget: 1,
  isHidden: false,
  isTiny: false,
  joinedAs: null,
  around: null,
  clusters: null,
  drawnWithout: [],
} as const

const isFading = ({ amount, target, veil, veilTarget }: Part): boolean =>
  amount !== target || veil !== veilTarget

function settled(part: Part): Settled {
  if (isFading(part) || part.isHidden) return null
  if (part.amount === 0) return 'solid'
  return part.veil === 1 ? 'glass' : null
}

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

/**
 * Something round has no edges, and an empty shape cannot be drawn. Neither can lines many times. What is
 * marked as `edgeless` has too many.
 */
function edgesOf(solid: Mesh): EdgesGeometry | null {
  if (solid instanceof InstancedMesh || solid.userData['edgeless'] === true) return null
  const sharp = new EdgesGeometry(solid.geometry, 30)
  return sharp.getAttribute('position').count > 0 ? sharp : null
}

/** In pixels from the middle to the edge. The two differ, so that nothing blinks between them. */
export const [TINY_BELOW, SEEN_FROM] = [2.5, 3.5] as const
/** The same for what is solid, which can be seen when it is smaller. */
export const [TINY_SOLID_BELOW, SOLID_SEEN_FROM] = [1.5, 2] as const
/**
 * The same for what is drawn by itself, mostly because it moves, such as a fan. Each of these costs as much time
 * as a whole floor that is drawn together. What tells a state stays: see `tellsState`.
 */
export const [TINY_ALONE_BELOW, ALONE_SEEN_FROM] = [5, 6] as const

/**
 * Lamps and all else with a colour in `userData.signal` tell how something is. They are seen for as long as
 * what stands still, and so is what is marked as `seenFromAfar`, such as the flag of a breaker.
 */
const tellsState = ({ userData }: Mesh): boolean =>
  userData['seenFromAfar'] === true || userData['signal'] !== undefined

function clustersAround(solid: Mesh): Box3[] {
  solid.updateWorldMatrix(true, false)
  return clustersOf(solid.geometry).map(({ around }) =>
    around.clone().applyMatrix4(solid.matrixWorld),
  )
}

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

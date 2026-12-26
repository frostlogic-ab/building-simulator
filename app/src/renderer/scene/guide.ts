import {
  CircleGeometry,
  CylinderGeometry,
  DoubleSide,
  Group,
  LineBasicNodeMaterial,
  LineSegments,
  EdgesGeometry,
  Mesh,
  MeshBasicNodeMaterial,
  type NodeMaterial,
  type Object3D,
  RingGeometry,
} from 'three/webgpu'
import { color, float, mix, normalView, positionViewDirection, uv } from 'three/tsl'

/** The ring around where something will stand, from the 3D design. */
const RING = { inner: 0.86, outer: 1 }
/** The light that rises from the ring, which shows the place from far away. */
const BEAM = { radius: 0.93, height: 2.4 }
const ORANGE = 0xff7a10

/** The design draws over everything in front, so that a desk never hides the place. */
const OVER = { transparent: true, depthTest: false, depthWrite: false, fog: false } as const

function flat(opacity: number): NodeMaterial {
  const material = new MeshBasicNodeMaterial({ ...OVER, side: DoubleSide })
  material.colorNode = color(ORANGE).mul(1.6)
  material.opacityNode = float(opacity)
  return material
}

function rising(): NodeMaterial {
  const material = new MeshBasicNodeMaterial({ ...OVER, side: DoubleSide })
  material.colorNode = color(ORANGE)
  material.opacityNode = uv().y.oneMinus().pow(2).mul(0.55)
  return material
}

function seeThrough(): NodeMaterial {
  const material = new MeshBasicNodeMaterial(OVER)
  const facing = normalView.dot(positionViewDirection).abs().oneMinus()
  material.colorNode = mix(color(0xffb36b), color(0xfff1e0), facing)
  material.opacityNode = facing.mul(0.35).add(0.3)
  return material
}

function edge(): LineBasicNodeMaterial {
  const material = new LineBasicNodeMaterial(OVER)
  material.colorNode = color(0xfff1e0)
  material.opacityNode = float(0.8)
  return material
}

/** Shows where something will stand: a see-through model on a ring on the floor. */
export class Guide {
  readonly object = new Group()
  private readonly body = seeThrough()
  private readonly edges = edge()
  private model: Object3D | null = null

  constructor() {
    this.object.name = 'guide'
    const ring = new Mesh(new RingGeometry(RING.inner, RING.outer, 64), flat(1))
    const disc = new Mesh(new CircleGeometry(RING.inner, 48), flat(0.35))
    for (const lying of [ring, disc]) {
      lying.rotation.x = -Math.PI / 2
      lying.position.y = 0.02
    }
    const { radius, height } = BEAM
    const beam = new Mesh(new CylinderGeometry(radius, radius, height, 48, 1, true), rising())
    beam.position.y = height / 2
    for (const [i, part] of [disc, beam, ring].entries()) {
      part.renderOrder = 8 + i
      this.object.add(part)
    }
  }

  /** Shows `model` from now on, which belongs to the guide then. */
  setModel(model: Object3D): void {
    this.clear()
    const solids: Mesh[] = []
    model.traverse((object) => {
      if (object instanceof Mesh) solids.push(object as Mesh)
    })
    for (const solid of solids) {
      solid.material = this.body
      solid.castShadow = solid.receiveShadow = false
      solid.renderOrder = 11
      const lines = new LineSegments(new EdgesGeometry(solid.geometry, 30), this.edges)
      lines.renderOrder = 12
      solid.add(lines)
    }
    this.model = model
    this.object.add(model)
  }

  /** Holds the model so many metres above the ring. */
  lift(metres: number): void {
    this.model?.position.setY(metres)
  }

  /** Takes the model away. */
  clear(): void {
    const { model } = this
    if (!model) return
    model.traverse((object) => {
      if (object instanceof Mesh || object instanceof LineSegments) {
        ;(object as Mesh).geometry.dispose()
      }
    })
    this.object.remove(model)
    this.model = null
  }
}

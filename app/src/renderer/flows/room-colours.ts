import {
  BackSide,
  Box3,
  BoxGeometry,
  Color,
  Mesh,
  MeshBasicNodeMaterial,
  type Node,
  Vector3,
} from 'three/webgpu'
import {
  cameraFar,
  cameraNear,
  cameraPosition,
  max,
  min,
  normalize,
  perspectiveDepthToViewZ,
  positionView,
  positionWorld,
  exp,
  step,
  uniform,
} from 'three/tsl'
import { roomTemperature } from '../building/conditions'
import type { Stage } from '../scene/stage'
import type { Building } from '../state/building'
import { colourOf } from './scales'

/** How much of the colour is on the closest and on the farthest things in a room. */
const [NEAREST, FARTHEST] = [0.24, 0.58]
/** At this many metres into the room, two thirds of the way between them is done. */
const DEPTH = 4

interface Tinted {
  id: string
  mesh: Mesh
  colour: Color
  /** The colour that it goes to. */
  wanted: Color
  isNew: boolean
}

/** Fills each room with the colour of its temperature, while that is what the user looks at. */
export class RoomColours {
  private readonly material: MeshBasicNodeMaterial
  private rooms: Tinted[] = []
  private built: Building['model']['rooms'] | undefined
  private readonly amount = uniform(0)
  private isShown = false
  private isInPicture: (room: string) => boolean = () => true

  constructor(private readonly stage: Stage) {
    this.material = createMaterial(stage.depth, this.amount)
    stage.onFrame((seconds) => {
      // The boxes must be in the picture when their shader is made.
      if (seconds === 0) return
      const share = 1 - Math.exp(-seconds * 6)
      this.amount.value += ((this.isShown ? 1 : 0) - this.amount.value) * share
      for (const { id, mesh } of this.rooms) {
        mesh.visible = this.amount.value > 0.002 && this.isInPicture(id)
      }
    })
    stage.onCut(() => {
      for (const { colour, wanted } of this.rooms) colour.copy(wanted)
    })
  }

  /** `isInPicture` tells which rooms are not on a floor that is cut away. */
  show(isShown: boolean, isInPicture: (room: string) => boolean): void {
    this.isShown = isShown
    this.isInPicture = isInPicture
  }

  update(building: Building): void {
    const { rooms } = building.model
    if (rooms !== this.built) {
      this.built = rooms
      for (const { mesh } of this.rooms) {
        mesh.removeFromParent()
        mesh.geometry.dispose()
      }
      this.rooms = rooms.map((room) => this.fill(room))
    }
    for (const room of this.rooms) {
      const celsius = roomTemperature(building, room.id)
      // A room that nothing measures has no colour, as it has no number.
      room.mesh.scale.setScalar(celsius === undefined ? 0 : 1)
      if (celsius === undefined) continue
      room.colour.lerp(colourOf('room', celsius, room.wanted), room.isNew ? 1 : 0.2)
      room.isNew = false
    }
  }

  private fill({ id, position, size }: Building['model']['rooms'][number]): Tinted {
    const from = new Vector3(position.x_m, position.z_m, -position.y_m - size.depth_m)
    const box = new Box3(
      from,
      from.clone().add(new Vector3(size.width_m, size.height_m, size.depth_m)),
    )
    const colour = new Color()
    const mesh = new Mesh(new BoxGeometry(size.width_m, size.height_m, size.depth_m), this.material)
    box.getCenter(mesh.position)
    mesh.userData['box'] = box
    mesh.userData['colour'] = colour
    this.stage.addOver(mesh)
    return { id, mesh, colour, wanted: new Color(), isNew: true }
  }
}

/** The colour lies like a thin mist in the room, thicker on what is farther in. */
function createMaterial(depth: Node<'float'>, amount: Node<'float'>): MeshBasicNodeMaterial {
  const nowhere = new Box3(new Vector3(), new Vector3())
  const boxOf = (object: { userData: Record<string, unknown> } | null) =>
    (object?.userData['box'] as Box3 | undefined) ?? nowhere
  const from = uniform(new Vector3()).onObjectUpdate(({ object }) => boxOf(object).min)
  const to = uniform(new Vector3()).onObjectUpdate(({ object }) => boxOf(object).max)
  const colour = uniform(new Color()).onObjectUpdate(
    ({ object }) => (object?.userData['colour'] as Color | undefined) ?? new Color(),
  )

  // The back of the box is always in the picture, also when the camera is in the room.
  const material = new MeshBasicNodeMaterial({
    side: BackSide,
    transparent: true,
    depthWrite: false,
    fog: false,
  })
  const ray = positionWorld.sub(cameraPosition)
  const direction = normalize(ray)
  const [a, b] = [from, to].map((corner) => corner.sub(cameraPosition).div(direction))
  if (!a || !b) throw new Error('A box has two corners')
  const low = min(a, b)
  const enters = max(max(low.x, low.y), low.z).max(0)
  const solidZ = perspectiveDepthToViewZ(depth, cameraNear, cameraFar)
  // How far away the surface behind this pixel is, but not farther than the wall of the room
  const seen = ray.length().mul(min(solidZ.div(positionView.z), 1))
  const inside = seen.sub(enters)
  const mist = exp(inside.max(0).div(-DEPTH)).oneMinus()
  material.colorNode = colour
  material.opacityNode = mist
    .mul(FARTHEST - NEAREST)
    .add(NEAREST)
    // Leaves reach a little out of the open side.
    .mul(step(-0.3, inside))
    .mul(amount)
  return material
}

import { Group, type Mesh, type Object3D } from 'three/webgpu'
import type { Equipment, Model } from '../../shared/api'
import type { Materials } from '../scene/materials'
import { createAhu } from './ahu'
import { type Connections, createConnections } from './connections'
import { createElectricHeater, isElectricHeater } from './electric-heater'
import type { EquipmentModel, Readings, Way } from './model'
import { createPlainBox, createShutOffValve } from './small'
import { type EquipmentType, TYPES } from './type'

type Built = Pick<Model, 'equipment' | 'connections' | 'rooms'>

/**
 * All equipment of a building in 3D, with its ducts and pipes. It stands in the coordinates of the
 * building in metres: x to the east, y up and z to the south.
 */
export class Installation {
  readonly object = new Group()
  private models: ReadonlyMap<string, EquipmentModel> = new Map()
  private built: Built | undefined
  private connected: Connections | undefined

  constructor(private readonly materials: Materials) {
    this.object.name = 'installation'
  }

  /** Whether `model` has other equipment, sizes or connections than what is shown. */
  differsFrom({ equipment, connections, rooms }: Built): boolean {
    const { built } = this
    return (
      equipment !== built?.equipment || connections !== built.connections || rooms !== built.rooms
    )
  }

  /** Builds everything as it is in `model`, in place of what was there. */
  build(model: Built): void {
    this.object.traverse((object) => {
      if ('isMesh' in object) (object as Mesh).geometry.dispose()
    })
    this.object.clear()
    const { equipment, connections, rooms } = model
    this.built = { equipment, connections, rooms }
    this.models = new Map(
      equipment.flatMap((it) => {
        const made = this.create(it, model)
        return made ? [[it.id, made]] : []
      }),
    )
    this.object.add(...[...this.models.values()].map(({ object }) => object))
    this.connected = createConnections(model, this.models, this.materials)
    this.object.add(this.connected.object)
    this.object.updateMatrixWorld(true)
  }

  get(id: string): EquipmentModel | undefined {
    return this.models.get(id)
  }

  /** Its ducts and pipes. `undefined` before anything is built. */
  get connections(): Connections | undefined {
    return this.connected
  }

  /** The ways through the parts of all equipment, by the id that the core gives them. */
  get waysThroughParts(): ReadonlyMap<string, Way> {
    return new Map(
      [...this.models.values()].flatMap(({ id, ways }) =>
        Object.entries(ways).map(([way, it]): [string, Way] => [`${id}/${way}`, it]),
      ),
    )
  }

  /** Everything that can be seen, in the order of the building file. */
  get all(): EquipmentModel[] {
    return [...this.models.values()]
  }

  /** The equipment with this id, its ducts and pipes, and the equipment at their other ends. */
  connectedTo(id: string): Object3D[] {
    const joined = (this.built?.connections ?? []).filter(
      ({ from, to }) => from.id === id || to.id === id,
    )
    const equipment = new Set([id, ...joined.flatMap(({ from, to }) => [from.id, to.id])])
    const drawn = this.object.getObjectByName('connections')?.children ?? []
    return [
      ...[...equipment].flatMap((it) => this.models.get(it)?.object ?? []),
      ...drawn.filter(({ name }) => joined.some((connection) => connection.id === name)),
    ]
  }

  /** Moves everything on by so many seconds. With 0, nothing turns. */
  update(readings: Readings, seconds: number): void {
    for (const model of this.models.values()) model.update(readings, seconds)
  }

  /** What can be seen of the equipment that changes, in words. */
  describe(): string {
    return [...this.models.values()]
      .map((model) => model.describe())
      .filter((text) => text.includes(':'))
      .map((text) => `${text}.`)
      .join(' ')
  }

  private create(equipment: Equipment, model: Built): EquipmentModel | null {
    const type = TYPES[equipment.type]
    return type
      ? createEquipment(equipment, type, this.materials, sideOfSource(equipment, model))
      : null
  }
}

/** One piece of equipment. `side` is where the water of a valve comes from: 1 is the right. */
export function createEquipment(
  equipment: Equipment,
  type: EquipmentType,
  materials: Materials,
  side: 1 | -1 = 1,
): EquipmentModel {
  if (type.look.shapes.some(({ shape }) => shape === 'casing')) {
    return createAhu(equipment, type, materials)
  }
  if (type.look.shapes.length > 0) return createShutOffValve(equipment, type, materials, side)
  if (isElectricHeater(type)) return createElectricHeater(equipment, type, materials)
  return createPlainBox(equipment, type, materials)
}

/** On which side of a valve the equipment is that its water comes from. */
function sideOfSource({ id, position }: Equipment, { connections, equipment }: Built): 1 | -1 {
  const source = connections.find(({ to }) => to.id === id)?.from.id
  const x = equipment.find((it) => it.id === source)?.position.x_m ?? position.x_m
  return x >= position.x_m ? 1 : -1
}

import {
  Box3,
  InstancedMesh,
  Mesh,
  MeshStandardNodeMaterial,
  type Object3D,
  Raycaster,
  Vector3,
} from 'three/webgpu'
import { describe, expect, it, vi } from 'vitest'
import buildingFile from '../../../templates/supermarket/building.json'
import connectionsFile from '../../../templates/supermarket/connections.json'
import constructionsFile from '../../../templates/supermarket/constructions.json'
import equipmentFile from '../../../templates/supermarket/equipment.json'
import roomsFile from '../../../templates/supermarket/rooms.json'
import {
  BuildingView,
  createBuildingModel,
  litRoomsOf,
} from '../../src/renderer/building/building-view'
import { fillShelf, Goods, placeAt, PRODUCTS, showGoods } from '../../src/renderer/building/goods'
import { footprintsOf, type Plan, planOf, type RoomPlan } from '../../src/renderer/building/plan'
import { FURNITURE_SETS } from '../../src/renderer/building/rooms'
import { HALL_HEIGHT } from '../../src/renderer/building/shell'
import { canSee, obstaclesIn } from '../../src/renderer/building/sight'
import { distanceToFit } from '../../src/renderer/scene/camera'
import { Fades, type Look } from '../../src/renderer/scene/fade'
import { type Materials, paintNameAt } from '../../src/renderer/scene/materials'
import type { Point } from '../../src/renderer/scene/geometry'
import type { Stage } from '../../src/renderer/scene/stage'
import { cellFor, forgetWords } from '../../src/renderer/scene/words'
import type { Building } from '../../src/renderer/state/building'
import { Store } from '../../src/renderer/state/store'
import type { Model, Room, ServerMessage } from '../../src/shared/api'
// As text, because the part of the page that is tested here has no Node to read files with.
import recording from '../fixtures/one-room.jsonl?raw'

/** Stands in for the library, which needs a browser to load its images. */
const materials = new Proxy({} as Materials, { get: () => new MeshStandardNodeMaterial() })

const state = new Store()
for (const line of recording.trimEnd().split('\n')) {
  const { at, received } = JSON.parse(line) as { at: number; received?: ServerMessage }
  if (received) state.receive(received, at)
}
const recorded = state.building
if (!recorded) throw new Error('The recording has no building')

/** The store as it is in `templates/supermarket/`. */
const supermarket: Model = {
  ...recorded.model,
  ...(constructionsFile as unknown as Pick<Model, 'constructions' | 'window_types'>),
  ...(buildingFile as unknown as Pick<Model, 'shell' | 'surroundings'>),
  rooms: roomsFile.rooms as unknown as Room[],
  stairs: [],
  equipment: equipmentFile.equipment as unknown as Model['equipment'],
  connections: connectionsFile.connections as unknown as Model['connections'],
}
const { shell, surroundings } = supermarket
if (!shell || !surroundings) throw new Error('The store has no outside')

const plan = planOf(supermarket)
const drawn = createBuildingModel(plan, materials, footprintsOf(supermarket, plan.turns))

const roomIn = ({ rooms }: Plan, id: string): RoomPlan => {
  const room = rooms.find((it) => it.id === id)
  if (!room) throw new Error(`There is no ${id}`)
  return room
}

function meshesIn(group: Object3D | undefined): Mesh[] {
  const meshes: Mesh[] = []
  group?.traverse((object) => {
    // The glass that a mesh can fade to has the same shape.
    if (object instanceof Mesh && !object.userData['twin']) meshes.push(object as Mesh)
  })
  return meshes
}

/** In how many places a mesh is drawn. */
const countOf = (mesh: Mesh): number => (mesh instanceof InstancedMesh ? mesh.count : 1)

const boundsOf = (meshes: readonly Mesh[]): Box3 => {
  const bounds = new Box3()
  for (const mesh of meshes) bounds.expandByObject(mesh)
  return bounds
}

/** The names of all materials in a group, also of those that share one mesh. */
function namesIn(group: Object3D | undefined): Set<string> {
  return new Set(
    meshesIn(group).flatMap(({ name, geometry }) => {
      const paint = geometry.attributes['paint']
      if (!paint) return [name]
      return Array.from({ length: paint.count }, (_, i) => paintNameAt(paint.getX(i)) ?? name)
    }),
  )
}

const hall = drawn.storeys.find(({ isHall }) => isHall)
const back = drawn.storeys.filter(({ isHall }) => !isHall)

describe('the hall', () => {
  it('has no wall between its parts, and real walls to the rooms at the back', () => {
    const shop = roomIn(plan, 'shop-floor')
    expect(roomIn(plan, 'entrance').openSides).toContain('right')
    expect([...shop.openSides].sort()).toEqual(['back', 'left'])
    expect(roomIn(plan, 'cold-aisle').openSides).toContain('front')
    for (const id of ['cold-room', 'bakery', 'plant-room']) {
      expect(roomIn(plan, id).openSides).toEqual([])
    }
  })

  it('is lit as one', () => {
    const lit = litRoomsOf(plan)
    const size = lit[0]?.inside.getSize(new Vector3())
    expect(size?.x).toBeGreaterThan(58)
    expect(size?.z).toBeGreaterThan(35)
    expect(lit).toHaveLength(plan.rooms.length - 2)
  })

  it('is a storey of its own, which is cut at the height of the rooms beside it', () => {
    expect(hall?.rooms.map(({ id }) => id)).toEqual(['entrance', 'shop-floor', 'cold-aisle'])
    const ground = back.find(({ rooms }) => rooms.some(({ id }) => id === 'dry-storage'))
    expect(back).toHaveLength(2)
    expect(hall?.floorCut).toBeLessThan(HALL_HEIGHT)
    expect(hall?.floorCut).toBeCloseTo(ground?.floorCut ?? 0)
  })

  it('has a roof on wooden beams, and only the beams where it is open', () => {
    const beams = meshesIn(hall?.lid).filter(({ name }) => name === 'glulam')
    const { min, max } = boundsOf(beams)
    const { inside } = roomIn(plan, 'shop-floor')
    expect(max.y).toBeLessThanOrEqual(inside.to[1])
    expect(max.z - min.z).toBeGreaterThan(35)
    const open = plan.exterior.roof.beams?.open ?? 0
    expect(open).toBe(shell.roof.beams?.open_m)
    // The roof over that part goes away with the front.
    const under = (group: Object3D | undefined, z: number) => {
      const ray = new Raycaster(new Vector3(inside.from[0] + 20.3, 20, z), new Vector3(0, -1, 0))
      const names = meshesIn(group).filter((mesh) => ray.intersectObject(mesh, false).length > 0)
      return names.map(({ name }) => name).filter((name) => name !== 'glulam')
    }
    expect(under(hall?.lid, inside.to[2] - open + 1.5)).toEqual([])
    expect(under(hall?.frontLid, inside.to[2] - open + 1.5)).not.toEqual([])
    expect(under(hall?.front, inside.to[2] - open + 1.5)).toEqual([])
    expect(under(hall?.lid, inside.to[2] - open - 1.5)).not.toEqual([])
  })

  it('has a front of glass, and walls of wood', () => {
    expect(plan.exterior.hasShopWindow).toBe(true)
    expect([...namesIn(hall?.front)]).toEqual(expect.arrayContaining(['glass', 'plank']))
    const glass = boundsOf(meshesIn(hall?.front).filter(({ name }) => name === 'glass'))
    expect(glass.max.x - glass.min.x).toBeGreaterThan(55)
    expect(glass.max.y).toBeGreaterThan(4)
    expect(namesIn(hall?.shell)).toContain('plank')
  })

  it('has a glazed entrance to the west', () => {
    expect(plan.exterior.entrance?.side).toBe('left')
    const { openings = [] } = roomIn(plan, 'entrance').walls.left ?? {}
    const door = openings.find(({ sill }) => sill === 0)
    expect((door?.to ?? 0) - (door?.from ?? 0)).toBeCloseTo(shell.entrance?.width_m ?? 0, 0)
  })
})

describe('the door for goods', () => {
  const opening = (it: Plan) =>
    roomIn(it, 'goods-reception').walls.right?.openings.find(({ isGoodsDoor }) => isGoodsDoor)

  it('is as wide as in the building file', () => {
    const { from, to } = opening(plan) ?? { from: 0, to: 0 }
    expect(to - from).toBeCloseTo(3.2)
  })

  it('is there only when the building file has one', () => {
    const { goods_door: _, ...others } = shell
    expect(opening(planOf({ ...supermarket, shell: others }))).toBeUndefined()
  })
})

describe('the signs', () => {
  it('say what the building file says, and hang in the hall', () => {
    const texts = shell.signs?.map(({ text }) => text) ?? []
    expect(texts).toEqual(expect.arrayContaining(['MEJERI', 'KÖTT', 'BAGERI']))
    expect(plan.exterior.signs.map(({ text }) => text)).toEqual(texts)
    const signs = meshesIn(hall?.furnished?.furniture).filter(({ name }) => name === 'sign')
    expect(signs.length).toBeGreaterThan(0)
    const { min, max } = boundsOf(signs)
    expect(min.y).toBeGreaterThan(2.5)
    expect(max.y).toBeLessThan(5.2)
  })

  it('give light outside', () => {
    const outside = drawn.storeys.flatMap(({ shell: group, front }) => [
      ...namesIn(group),
      ...namesIn(front),
    ])
    expect(outside).toContain('litSign')
  })
})

describe('the furniture of the store', () => {
  it('has a set for every use in the building file', () => {
    for (const { use } of supermarket.rooms) expect(Object.keys(FURNITURE_SETS)).toContain(use)
  })

  it('has thousands of packages, drawn in few goes', () => {
    const goods = hall?.furnished?.goods
    const count = (group: Object3D | undefined) =>
      meshesIn(group).reduce((sum, mesh) => sum + countOf(mesh), 0)
    expect(count(goods?.object)).toBeGreaterThan(5000)
    for (const { near, far } of goods?.pieces ?? []) {
      expect(meshesIn(near).length).toBeLessThanOrEqual(5)
      expect(meshesIn(far).length).toBeLessThanOrEqual(2)
      expect(count(far)).toBeLessThanOrEqual(count(near))
    }
  })

  it('stands clear of all equipment', () => {
    const equipment = footprintsOf(supermarket, plan.turns).map(({ from, to }) =>
      new Box3(new Vector3(...from), new Vector3(...to)).expandByScalar(-0.1),
    )
    const place = new Vector3()
    for (const mesh of meshesIn(hall?.furnished?.goods.object)) {
      if (!(mesh instanceof InstancedMesh)) continue
      const all = mesh.instanceMatrix.array
      for (let i = 0; i < mesh.count; i++) {
        place.fromArray(all, i * 16 + 12)
        expect(equipment.some((it) => it.containsPoint(place))).toBe(false)
      }
    }
  })
})

describe('packages', () => {
  const goods = new Goods()
  goods.put('bottle', placeAt([1, 0, 1]), '#ff0000')
  goods.put('box', placeAt([1, 0, 0]), '#00ff00', false)
  goods.put('box', placeAt([40, 0, 1]), '#0000ff')
  const { pieces } = goods.build(materials)
  const triangles = (group: Object3D) =>
    meshesIn(group).reduce(
      (sum, { geometry }) =>
        sum + (geometry.index?.count ?? geometry.getAttribute('position').count) / 3,
      0,
    )

  it('are in pieces of the floor that change by themselves', () => {
    expect(goods.count).toBe(3)
    expect(pieces).toHaveLength(2)
  })

  it('have fewer details far away, where nobody sees what stands behind another', () => {
    const [first] = pieces
    if (!first) throw new Error('There is no piece')
    expect(triangles(first.far)).toBeLessThan(triangles(first.near) / 5)
    const inFront = meshesIn(first.far).map(countOf)
    expect(inFront).toEqual([1])
  })

  describe('from each distance', () => {
    const built = goods.build(materials)
    const placesIn = (group: Object3D) =>
      meshesIn(group).flatMap((mesh) => {
        if (!(mesh instanceof InstancedMesh)) throw new Error('It is not drawn many times')
        const { array } = mesh.instanceMatrix
        return Array.from({ length: mesh.count }, (_, i) =>
          [...array.slice(i * 16, i * 16 + 16)].map((it) => it.toFixed(3)).join(' '),
        )
      })
    const seenFrom = (x: number, show?: 'near' | 'both') => {
      showGoods(built, new Vector3(x, 1, 1), show)
      const seen = ({ visible }: Object3D) => visible
      const { pieces, all } = built
      return [
        pieces.map(({ near }) => near).map(seen),
        pieces.map(({ far }) => far).map(seen),
        all.visible,
      ]
    }

    it('have as many blocks in one go as in all pieces, in the same places', () => {
      const ofPieces = built.pieces.flatMap(({ far }) => placesIn(far))
      expect(ofPieces).toHaveLength(2)
      expect(placesIn(built.all).toSorted()).toEqual(ofPieces.toSorted())
    })

    it('are there once: as packages, as the blocks of a piece, or as those of all pieces', () => {
      expect(seenFrom(200)).toEqual([[false, false], [false, false], true])
      expect(seenFrom(1)).toEqual([[true, false], [false, true], false])
      expect(seenFrom(40)).toEqual([[false, true], [true, false], false])
      expect(seenFrom(20)).toEqual([[false, false], [false, false], true])
      expect(seenFrom(200, 'near')).toEqual([[true, true], [false, false], false])
      // While shaders are made, all of it must be in the picture.
      expect(seenFrom(200, 'both')).toEqual([[true, true], [true, true], true])
      expect(seenFrom(200)).toEqual([[false, false], [false, false], true])
    })

    it('do not change to and fro where the camera stands still', () => {
      const first = ([near]: ReturnType<typeof seenFrom>) => (near as boolean[])[0]
      expect([-15, -18, -20, -18, -15].map((x) => first(seenFrom(x)))).toEqual([
        true,
        true,
        false,
        false,
        true,
      ])
    })
  })

  it('on the highest board are all seen from far away, and only the first row on the others', () => {
    const countOn = (isTop: boolean) => {
      const shelf = new Goods()
      // Nothing is left out, so both rows are full.
      const random = () => 0.5
      fillShelf(shelf, placeAt([1, 0, 1]), [2, 0.3, 0.38], PRODUCTS.drink, random, { isTop })
      const [piece] = shelf.build(materials).pieces
      const far = meshesIn(piece?.far).reduce((sum, mesh) => sum + countOf(mesh), 0)
      return { far, all: shelf.count }
    }
    const top = countOn(true)
    expect(top.far).toBe(top.all)
    const lower = countOn(false)
    expect(lower.all).toBe(top.all)
    expect(lower.far).toBe(lower.all / 2)
  })
})

describe('the words of the signs', () => {
  it('each have a place of their own, as many as the core allows', () => {
    forgetWords()
    const places = Array.from({ length: 62 }, (_, i) =>
      JSON.stringify(cellFor(`SIGN ${String(i)}`)),
    )
    expect(new Set(places).size).toBe(62)
    // The next building has all of the room again.
    forgetWords()
    expect(JSON.stringify(cellFor('OTHER'))).toBe(places[0])
  })
})

describe('outside', () => {
  it('has a car park, a sign pillar and a lorry', () => {
    const names = namesIn(drawn.surroundings.object)
    expect([...names]).toEqual(
      expect.arrayContaining(['asphalt', 'carGlass', 'tyre', 'redPaint', 'chrome', 'litSign']),
    )
  })

  it('has none of them when the building file has none', () => {
    const { car_park: _, ...others } = surroundings
    const it = planOf({ ...supermarket, surroundings: { ...others, lorry: false } })
    const names = namesIn(createBuildingModel(it, materials).surroundings.object)
    for (const name of ['carGlass', 'tyre', 'litSign']) expect(names).not.toContain(name)
  })

  it('has no lorry in front of the side that is cut open', () => {
    const { car_park: _, ...others } = surroundings
    const tyres = (side: 'east' | 'south') => {
      const goods_door = { side, offset_m: 5, width_m: 3 }
      const it = planOf({
        ...supermarket,
        shell: { ...shell, goods_door },
        surroundings: { ...others, lorry: true },
      })
      return namesIn(createBuildingModel(it, materials).surroundings.object).has('tyre')
    }
    expect(tyres('east')).toBe(true)
    expect(tyres('south')).toBe(false)
  })

  it('has the cars in front of the entrance, beside the building', () => {
    const cars = meshesIn(drawn.surroundings.object).filter(({ name }) => name === 'redPaint')
    expect(boundsOf(cars).max.x).toBeLessThan(plan.outline.from[0])
  })
})

describe('the tag of a room', () => {
  const obstacles = obstaclesIn(plan)
  /** From in front of the store, high above it. */
  const EYE: Point = [20, 60, 90]
  const isSeen = (id: string, cut: number | null, isFrontClosed = false) => {
    const { from, to } = roomIn(plan, id).inside
    return canSee(EYE, [from[0] + 0.15, to[1] + 0.04, to[2]], obstacles, { cut, isFrontClosed })
  }

  it('is not there behind a wall or under a roof', () => {
    expect(isSeen('bakery', null)).toBe(false)
    expect(isSeen('dry-storage', null)).toBe(false)
  })

  it('is there when the building is cut open above the room', () => {
    const cut = back.find(({ base }) => base < 1)?.cut ?? 0
    expect(isSeen('bakery', cut)).toBe(true)
    expect(isSeen('dry-storage', cut)).toBe(true)
  })

  it('is there through the open part of the roof, until the front is closed', () => {
    const at: Point = [roomIn(plan, 'shop-floor').inside.from[0] + 20, 0.1, -5]
    expect(canSee(EYE, at, obstacles, { cut: null, isFrontClosed: false })).toBe(true)
    expect(canSee(EYE, at, obstacles, { cut: null, isFrontClosed: true })).toBe(false)
  })
})

/** The store on a stage that only remembers what it is told. */
function onStage() {
  const fades = new Fades(() => true)
  const looks = new Map<Object3D, Look>()
  const fade = fades.fade.bind(fades)
  vi.spyOn(fades, 'fade').mockImplementation((group, look) => {
    looks.set(group, look)
    fade(group, look)
  })
  const views: { box: Box3; direction: Point }[] = []
  const stage = {
    fades,
    show: vi.fn(),
    rig: {
      flyTo: (box: Box3, direction: Point) => views.push({ box, direction }),
    },
    onFrame: vi.fn(),
    onCut: vi.fn(),
    setSky: vi.fn(),
    setSkyDim: vi.fn(),
    setLamps: vi.fn(),
    refreshLight: vi.fn(),
    refreshShadow: vi.fn(),
  } as unknown as Stage
  const view = new BuildingView(stage, materials)
  view.update({ ...recorded, model: supermarket } as Building)
  return { view, views, looks }
}

describe('a floor that is looked into', () => {
  const { view, looks } = onStage()
  const { inside } = roomIn(plan, 'shop-floor')
  const open = shell.roof.beams?.open_m ?? 0
  /** Over how many of ten places side by side the roof is, above the beams. */
  const over = (z: number) => {
    const shown = [...looks].filter(([, look]) => look === 'solid')
    const meshes = shown.flatMap(([group]) => meshesIn(group))
    return Array.from({ length: 10 }, (_, i) => {
      const from = new Vector3(inside.from[0] + 18 + i * 0.77, 20, z)
      const ray = new Raycaster(from, new Vector3(0, -1, 0))
      // What was gone is on another layer until it has faded in.
      ray.layers.enableAll()
      const hits = ray.intersectObjects(meshes, false)
      return hits.some(({ point }) => point.y > inside.to[1] + 0.05)
    }).filter(Boolean).length
  }
  const [front, rear] = [inside.to[2] - open + 1.5, inside.to[2] - open - 1.5]

  it.each([false, true])('has no roof over the hall when the front is closed: %s', (isClosed) => {
    view.setTopFloor(null)
    view.setFrontClosed(isClosed)
    // Between the beams one looks down into the hall while the front is open.
    expect(over(front)).toBe(isClosed ? 10 : 0)
    expect(over(rear)).toBe(10)

    view.setTopFloor(1)
    expect(over(front)).toBe(0)
    expect(over(rear)).toBe(0)
    // The glass in front of the hall stays.
    const solid = [...looks].filter(([, look]) => look === 'solid').flatMap(([it]) => meshesIn(it))
    const glass = boundsOf(solid.filter(({ name }) => name === 'glass'))
    expect(glass.max.z > inside.to[2]).toBe(isClosed)
  })
})

describe('the first look at the store', () => {
  /** What the bars and the panels leave free, at the width of each window. */
  it.each([
    ['wide', { width: 1440, height: 900 }, { left: 212, right: 336, top: 48, bottom: 80 }],
    ['narrow', { width: 860, height: 700 }, { left: 212, right: 0, top: 48, bottom: 80 }],
  ])('has all of it in a %s window', (_, size, insets) => {
    const [first] = onStage().views
    if (!first) throw new Error('The camera did not go anywhere')
    const { outline } = plan
    expect(first.box.containsPoint(new Vector3(...outline.from))).toBe(true)
    expect(first.box.containsPoint(new Vector3(...outline.to))).toBe(true)
    // The camera can go as far away as that.
    const away = distanceToFit(first.box, first.direction, 30, size, insets)
    expect(away).toBeGreaterThan(50)
    expect(away).toBeLessThan(400)
    // One looks down between the beams.
    expect(first.direction[1]).toBeGreaterThan(0.4)
  })
})

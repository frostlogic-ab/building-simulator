import {
  Box3,
  type Group,
  Mesh,
  MeshStandardNodeMaterial,
  type Object3D,
  Sprite,
  Vector3,
} from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import { BuildingView, createBuildingModel } from '../../src/renderer/building/building-view'
import { seasonOf, weatherLook } from '../../src/renderer/building/conditions'
import { type Block, type Plan, planOf, type ViewSide } from '../../src/renderer/building/plan'
import { Fades } from '../../src/renderer/scene/fade'
import { type MaterialName, type Materials, snowCover } from '../../src/renderer/scene/materials'
import type { Content, Stage } from '../../src/renderer/scene/stage'
import { Store } from '../../src/renderer/state/store'
import type { Model, RoofShape, ServerMessage, WallCover, WeatherNow } from '../../src/shared/api'
// As text, because the part of the page that is tested here has no Node to read files with.
import recording from '../fixtures/one-room.jsonl?raw'
import plankHouse from '../fixtures/plank-house.json'

/** Stands in for the library, which needs a browser to load its images. */
const materials = new Proxy({} as Materials, { get: () => new MeshStandardNodeMaterial() })

const store = new Store()
for (const line of recording.trimEnd().split('\n')) {
  const { at, received } = JSON.parse(line) as { at: number; received?: ServerMessage }
  if (received) store.receive(received, at)
}
const { building } = store
if (!building) throw new Error('The recording has no building')

/** The room of the recording. Nothing stands on its roof, so that it can have another shape. */
const plain: Model = {
  ...building.model,
  equipment: building.model.equipment.filter(({ room }) => room !== undefined),
}
/** The same room in a building file with another shell and other surroundings. */
const house = { ...plain, ...plankHouse } as Model
const { shell: houseShell } = house
if (!houseShell) throw new Error('The fixture has no shell')

const withWall = (wall: WallCover): Model => ({ ...house, shell: { ...houseShell, wall } })
const withRoof = (shape: RoofShape): Model => ({
  ...house,
  shell: { ...houseShell, roof: { ...houseShell.roof, shape } },
})

function build(it: Model) {
  const plan = planOf(it)
  const model = createBuildingModel(plan, materials)
  const [storey] = model.storeys
  if (!storey) throw new Error('The building has no floor')
  return { plan, model, storey }
}

function meshesIn(group: Object3D): Mesh[] {
  const meshes: Mesh[] = []
  group.traverse((object) => {
    // The glass that a mesh can fade to has the same shape.
    if (object instanceof Mesh && !object.userData['twin']) meshes.push(object as Mesh)
  })
  return meshes
}

const namesIn = (group: Object3D) => new Set(meshesIn(group).map(({ name }) => name))

/** The corners of everything in the group, or only of what is made of one material. */
function cornersIn(group: Object3D, material?: MaterialName): Vector3[] {
  return meshesIn(group)
    .filter(({ name }) => material === undefined || name === material)
    .flatMap(({ geometry }) => {
      const position = geometry.getAttribute('position')
      return Array.from({ length: position.count }, (_, i) =>
        new Vector3().fromBufferAttribute(position, i),
      )
    })
}

/** What the outside of a wall is made of. */
function outsideOf(group: Group, { outline }: Plan, side: ViewSide): Set<string> {
  const { from, to } = outline
  const skin: Record<ViewSide, Block> = {
    front: { from: [from[0], 0, to[2]], to },
    back: { from, to: [to[0], to[1], from[2]] },
    left: { from, to: [from[0], to[1], to[2]] },
    right: { from: [to[0], from[1], from[2]], to },
  }
  const { from: low, to: high } = skin[side]
  const box = new Box3(new Vector3(...low), new Vector3(...high)).expandByScalar(0.01)
  const names = meshesIn(group)
    .filter(({ name }) =>
      cornersIn(group, name as MaterialName).some((it) => box.containsPoint(it)),
    )
    .map(({ name }) => name)
  return new Set(names)
}

describe('the shell in a building file', () => {
  it.each([
    ['brick', 'brick'],
    ['concrete', 'concrete'],
    ['plank', 'plank'],
    ['plaster', 'plaster'],
    ['sheet-metal', 'sheetMetal'],
  ] as const)('has walls of %s all around', (wall, material) => {
    const { plan, storey } = build(withWall(wall))
    for (const side of ['back', 'left', 'right'] as const) {
      expect(outsideOf(storey.shell, plan, side)).toContain(material)
    }
    // Nothing is left of the material of another building.
    if (wall !== 'brick') expect(namesIn(storey.shell)).not.toContain('brick')
  })

  it.each(['flat', 'shed', 'gable'] as const)('has a %s roof', (shape) => {
    const { plan, storey } = build(withRoof(shape))
    const { from, to } = plan.outline
    const corners = cornersIn(storey.lid, 'sheetMetal')
    expect(corners.length).toBeGreaterThan(0)
    const top = Math.max(...corners.map(({ y }) => y))
    if (shape === 'flat') {
      expect(top - to[1]).toBeLessThan(0.1)
      return
    }
    expect(top - to[1]).toBeGreaterThan(1)
    // A gable roof is highest in the middle, and a shed roof above one of the walls.
    const highest = corners.filter(({ y }) => y > top - 0.01)
    const middle = (from[2] + to[2]) / 2
    for (const { z } of highest) {
      if (shape === 'gable') expect(z).toBeCloseTo(middle)
      else expect(Math.abs(z - middle)).toBeCloseTo((to[2] - from[2]) / 2)
    }
  })

  it('keeps the roof flat where equipment stands on it', () => {
    const { equipment } = building.model
    expect(planOf({ ...house, equipment }).exterior.roof.shape).toBe('flat')
  })

  it('closes the front with glass or with a wall', () => {
    const glass = namesIn(build(house).storey.front)
    expect([...glass]).toEqual(expect.arrayContaining(['glass', 'frame', 'roofing']))
    const { plan, storey } = build({ ...house, shell: { ...houseShell, front: 'walls' } })
    expect(outsideOf(storey.front, plan, 'front')).toContain('plank')
    expect(namesIn(storey.front)).not.toContain('glass')
  })

  it('has its doors on the side and at the place that the file says', () => {
    const { outline, rooms, turns } = planOf(house)
    // The view is from the north, so the east is on the left, and the south is far away.
    expect(turns).toBe(2)
    const { entrance } = planOf(house).exterior
    expect(entrance).toMatchObject({ side: 'left', at: outline.from[0] })
    const doors = rooms[0]?.walls.left?.openings.filter((it) => it.isEntrance) ?? []
    expect(doors).toHaveLength(1)
    const [door] = doors
    const south = rooms[0]?.inside.from[2] ?? 0
    expect((door?.from ?? 0) - south).toBeCloseTo(2)
    expect((door?.to ?? 0) - south).toBeCloseTo(5)
    // The lamp below the roof over the doors
    expect(namesIn(build(house).storey.shell)).toContain('street')
  })

  it('looks as before in a file without one', () => {
    const { plan, storey } = build(plain)
    expect(plan.exterior).toMatchObject({ isFrontGlazed: false, entrance: null })
    expect(namesIn(storey.front)).not.toContain('frame')
  })
})

describe('the surroundings in a building file', () => {
  const around = (changes: Partial<NonNullable<Model['surroundings']>>) => {
    const { surroundings } = house
    if (!surroundings) throw new Error('The fixture has no surroundings')
    return build({ ...house, surroundings: { ...surroundings, ...changes } }).model.surroundings
  }

  it('has the trees that the file says', () => {
    const has = (trees: 'mixed' | 'spruce' | 'birch' | 'none') => {
      const names = namesIn(around({ trees }).object)
      return [names.has('spruce'), names.has('birchLeaf')]
    }
    expect(has('mixed')).toEqual([true, true])
    expect(has('spruce')).toEqual([true, false])
    expect(has('birch')).toEqual([false, true])
    expect(has('none')).toEqual([false, false])
  })

  it('has street lamps and a city only when the file says so', () => {
    expect(around({ street_lamps: true }).lamps.length).toBeGreaterThan(0)
    expect(around({ street_lamps: false }).lamps).toEqual([])
    expect(namesIn(around({ backdrop: 'city' }).object)).toContain('city')
    expect(namesIn(around({ backdrop: 'open' }).object)).not.toContain('city')
  })

  it('shows the soil and the rock, with the pipes that come in', () => {
    const { object } = around({ services: ['district-heating', 'electricity', 'water'] })
    expect([...namesIn(object)]).toEqual(expect.arrayContaining(['ground', 'soil', 'rock']))
    const withNone = cornersIn(around({ services: [] }).object).length
    const withOne = cornersIn(around({ services: ['water'] }).object).length
    expect(withOne).toBeGreaterThan(withNone)
    expect(cornersIn(object).length).toBeGreaterThan(withOne)
  })
})

describe('the pipes in the ground', () => {
  it('are not drawn twice when equipment brings them in', () => {
    const { surroundings } = house
    if (!surroundings) throw new Error('The fixture has no surroundings')
    const services: typeof surroundings.services = ['district-heating', 'water']
    const heated: Model = { ...house, surroundings: { ...surroundings, services } }
    expect(planOf(heated).exterior.surroundings.services).toEqual(services)
    const [example] = heated.equipment
    if (!example) throw new Error('The building has no equipment')
    const network = { ...example, id: 'network', type: 'district-heating' }
    const withNetwork = planOf({ ...heated, equipment: [...heated.equipment, network] })
    expect(withNetwork.exterior.surroundings.services).toEqual(['water'])
    // The service and the part that brings it in do not have the same name.
    const main = { ...example, id: 'main', type: 'water-main' }
    const withBoth = planOf({ ...heated, equipment: [...heated.equipment, network, main] })
    expect(withBoth.exterior.surroundings.services).toEqual([])
  })
})

describe('the weather around the building', () => {
  /** Shows the house in this weather, with everything but a renderer. */
  function show(changes: Partial<WeatherNow>) {
    if (!building) throw new Error('The recording has no building')
    let frame: (seconds: number) => void = () => undefined
    let cut: () => void = () => undefined
    let content: Content | undefined
    const nothing = () => undefined
    const stage = {
      fades: new Fades(() => true),
      rig: { flyTo: nothing, camera: { position: new Vector3(0, 10, 40) } },
      onFrame: (listener: typeof frame) => {
        frame = listener
        return nothing
      },
      onCut: (listener: typeof cut) => {
        cut = listener
        return nothing
      },
      lessMotion: false,
      show: (shown: Content) => {
        content = shown
      },
      setSky: nothing,
      setLamps: nothing,
      setSkyDim: nothing,
      refreshLight: nothing,
    } as unknown as Stage
    const view = new BuildingView(stage, materials)
    const update = (next: Partial<WeatherNow>) => {
      view.update({ ...building, model: house, weather: { ...building.weather, ...next } })
      // Long enough for the snow to come or to go
      for (let i = 0; i < 60; i++) frame(0.1)
      const seen = { onRoof: false, onGround: snowCover.value, sprites: [] as boolean[] }
      content?.object.traverseVisible((object) => {
        if (object instanceof Mesh && object.name === 'snow') seen.onRoof = true
      })
      content?.object.traverse((object) => {
        if (object instanceof Sprite) seen.sprites.push(object.visible)
      })
      const [snows, rains] = seen.sprites
      return { onRoof: seen.onRoof, onGround: seen.onGround, snows, rains }
    }
    /** For how many seconds it has snowed and rained, and how far the wind has gone. */
    const inTheAir = () => {
      const { shown } = view as unknown as {
        shown: { falling: Record<'time' | 'drift', { value: number }> }
      }
      return [shown.falling.time.value, shown.falling.drift.value]
    }
    return {
      ...update(changes),
      update,
      inTheAir,
      cut: () => {
        cut()
      },
    }
  }

  it('has snow on the ground and the roof only when the core has calculated some', () => {
    const bare = { onRoof: false, onGround: 0 }
    const white = { onRoof: true, onGround: 1 }
    const { update } = show({ snow_depth: 12, temperature: -4 })
    expect(update({ snow_depth: 12, temperature: -4 })).toMatchObject(white)
    // Cold alone brings no snow, and what has fallen stays for a while when it gets warmer.
    expect(update({ snow_depth: 0, temperature: -15 })).toMatchObject(bare)
    expect(update({ snow_depth: 12, temperature: 3 })).toMatchObject(white)
    expect(update({ snow_depth: 0, temperature: 3 })).toMatchObject(bare)
  })

  it('lets it snow and rain only when the core has calculated it', () => {
    const { update } = show({})
    const dry = { snowfall: 0, rain: 0 }
    expect(update({ ...dry, temperature: -10 })).toMatchObject({ snows: false, rains: false })
    expect(update({ ...dry, snowfall: 0.8 })).toMatchObject({ snows: true, rains: false })
    expect(update({ ...dry, rain: 2 })).toMatchObject({ snows: false, rains: true })
  })

  it('begins again at each cut, so that a shot in the snow looks the same each time', () => {
    const { update, inTheAir, cut } = show({ snowfall: 0.8, wind_speed: 5 })
    const [seconds, metres] = inTheAir()
    expect(seconds).toBeGreaterThan(1)
    expect(metres).toBeGreaterThan(1)
    cut()
    expect(inTheAir()).toEqual([0, 0])
    update({ snowfall: 0.8, wind_speed: 5 })
    expect(inTheAir()).toEqual([seconds, metres])
  })

  it('covers the ground more when more snow lies', () => {
    const cover = (snow_depth: number) =>
      weatherLook({ weather: { ...building.weather, snow_depth } }).snowOnGround
    expect(cover(0)).toBe(0)
    expect(cover(0.4)).toBeGreaterThan(0)
    expect(cover(0.4)).toBeLessThan(cover(0.8))
    expect(cover(30)).toBe(1)
  })

  it('shows no weather that a recording from before does not have', () => {
    const { rain, snowfall, clouds, snow_depth, ...before } = building.weather
    expect([rain, snowfall, clouds, snow_depth].every((it) => typeof it === 'number')).toBe(true)
    const look = weatherLook({ weather: before as WeatherNow })
    expect(look).toMatchObject({ snowOnGround: 0, snow: 0, rain: 0, clouds: 0 })
  })

  it('has green grass and leaves in summer, and none in winter', () => {
    expect(seasonOf('2026-07-20T12:00:00')).toMatchObject({ green: 1, leaves: 1, autumn: 0 })
    expect(seasonOf('2026-01-20T12:00:00')).toMatchObject({ green: 0, leaves: 0 })
    expect(seasonOf('2026-10-05T12:00:00').autumn).toBeGreaterThan(0.9)
  })
})

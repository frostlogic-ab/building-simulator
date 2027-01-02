import { Group, IcosahedronGeometry, type Object3D } from 'three/webgpu'
import { cylinder, Parts, pipe, Pieces, type Point } from '../scene/geometry'
import type { MaterialName, Materials } from '../scene/materials'
import { createCity } from './city'
import {
  type Block,
  type EntrancePlan,
  GROUND,
  hasLorry,
  isOnGround,
  outlineOf,
  type Plan,
  PLANT_WALL,
  type ViewSide,
} from './plan'
import { randomFrom } from './random'
import { fill, grid } from './surfaces'
import { birches, spruces } from './trees'
import {
  addAsphalt,
  addCarPark,
  addLorry,
  awayFromLot,
  carParkLamps,
  carParkLot,
  insideLot,
  type Lot,
  yardLot,
} from './yard'

/** What is around a building, in the directions of its plan. */
export interface Surroundings {
  object: Object3D
  /** The piece of ground that is drawn, from the ground up to the tops of its trees. */
  site: Block
  /** Where the lamps along the path are. */
  lamps: Point[]
  /** The height at which the ground begins to fade into the haze. */
  hazeFrom: number
}

/** How far the ground goes on beside the building, and behind it. */
export const BESIDE = 12
const BEHIND = 15
/** The ground is this much lower than the floor. */
const STEP = 0.05
/** The size of the pieces that the ground is made of. */
const PIECE = 0.4
/** How deep the soil goes below the lowest floor, and how far down the rock is drawn. */
const SOIL_BELOW = 1.05
const LOWEST = -40
/** How deep the soil goes when there is no basement. */
const SHALLOW = -2.6
const TREE_HEIGHT = 11

/**
 * The ground with everything on it, as a piece that is cut out along the open side of the building.
 * There the soil and the rock can be seen, with the pipes and cables that come in.
 */
export function createSurroundings(plan: Plan, materials: Materials): Surroundings {
  const { surroundings } = plan.exterior
  const land = landOf(plan)
  const { x0, x1, z0, z1 } = land
  const ground = new Parts()
  addGround(ground, land)
  addStrata(ground, land)
  addBoulders(ground, land)
  if (surroundings.services.length > 0) addServices(ground, land, surroundings.services)
  if (land.path) addPath(ground, land, land.path)
  const { goodsDoor, carParkSide, entrance } = plan.exterior
  const { car_park: carPark, street_lamps: hasLamps } = surroundings
  const way = land.path && entrance?.side === carParkSide ? land.path : null
  const lamps = !hasLamps
    ? []
    : carPark && land.parking
      ? [...carParkLamps(land.building, land.parking, carPark.width_m, way), ...yardLamps(land)]
      : lampsOf(land)
  for (const lamp of lamps) addStreetLamp(ground, lamp)

  const vehicles = new Pieces()
  for (const lot of land.lots) addAsphalt(ground, lot)
  if (carPark && land.parking) {
    addCarPark(ground, vehicles, land.building, land.parking, carPark, way)
  }
  if (goodsDoor && hasLorry(plan.exterior)) addLorry(vehicles, land.building, goodsDoor)
  const trees = new Pieces()
  addTrees(trees, land, surroundings.trees, lamps)
  const object = new Group()
  object.add(ground.build(materials), vehicles.build(materials), trees.build(materials))
  const middle: Point = [(x0 + x1) / 2, GROUND, (z0 + z1) / 2]
  if (surroundings.backdrop === 'city') {
    const reach = Math.hypot(x1 - x0, z1 - z0) / 2
    object.add(...createCity(middle, reach, materials))
  }
  return {
    object,
    site: { from: [x0, land.soil, z0], to: [x1, GROUND + TREE_HEIGHT, z1] },
    lamps: lamps.map(([x, y, z]) => [x, y + LAMP.height - 0.15, z]),
    hazeFrom: land.soil - 0.1,
  }
}

/** The shape of the ground. */
interface Land {
  /** Its edges. */
  x0: number
  x1: number
  z0: number
  z1: number
  /** The building with all that belongs to it. */
  building: { x0: number; x1: number; z0: number; z1: number }
  /** What stands on the ground or in it, with its walls and floors. No ground is there. */
  feet: Block[]
  /** The underside of the soil, where the rock begins. */
  soil: number
  /** The way to the entrance, if there is one and it is not on the open side. */
  path: Path | null
  /** Where cars and lorries stand and drive. */
  lots: Lot[]
  /** The side with the car park. Nothing can stand in front of the side that is cut open. */
  parking: ViewSide | null
  heightAt: (x: number, z: number) => number
}

function landOf({ rooms, hollows, plant, outline, exterior }: Plan): Land {
  const { entrance, goodsDoor, carParkSide, surroundings } = exterior
  const feet = [...rooms, ...hollows]
    .filter(({ inside }) => inside.from[1] < GROUND + 0.5)
    .map((space): Block => {
      const [from, to] = outlineOf(space)
      return { from, to }
    })
  const blocks = [outline]
  if (plant && isOnGround(plant.from[1])) {
    const { from, to } = plant
    const foot: Block = {
      from: [from[0] - PLANT_WALL, from[1] - STEP, from[2] - PLANT_WALL],
      to: [to[0] + PLANT_WALL, to[1], to[2]],
    }
    feet.push(foot)
    blocks.push(foot)
  }
  const building = {
    x0: Math.min(...blocks.map(({ from }) => from[0])),
    x1: Math.max(...blocks.map(({ to }) => to[0])),
    z0: Math.min(...blocks.map(({ from }) => from[2])),
    z1: Math.max(...blocks.map(({ to }) => to[2])),
  }
  const deepest = Math.min(...feet.map(({ from }) => from[1]))
  const path = entrance && entrance.side !== 'front' ? pathOf(entrance) : null
  const parking = carParkSide === 'front' ? null : carParkSide
  const width = surroundings.car_park?.width_m ?? 0
  const lots = [
    ...(parking ? [carParkLot(building, parking, width)] : []),
    ...(goodsDoor && hasLorry(exterior) ? [yardLot(building, goodsDoor, BESIDE)] : []),
  ]
  const beside = (side: ViewSide, usual: number) =>
    parking === side ? Math.max(usual, width) : usual
  const heightAt = (x: number, z: number): number => {
    const away = Math.max(building.x0 - x, x - building.x1, building.z0 - z)
    // Flat along the building and along the path, and gentle hills further away.
    const share = Math.min(1, Math.max(0, away - 0.7) / 3)
    const fromLots = Math.min(Infinity, ...lots.map((lot) => awayFromLot(lot, x, z)))
    const level = Math.min(path ? awayFromPath(path, x, z) / 1.6 : 1, fromLots / 1.2, 1)
    const hills =
      Math.sin(x * 0.31 + 1.3) * Math.cos(z * 0.27) * 0.5 +
      Math.sin(x * 0.83 + z * 0.61) * 0.25 +
      Math.sin(x * 1.9 - z * 1.3) * 0.08
    // What was cleared away lies along the edge.
    const ragged = 0.6 + 0.4 * Math.sin(x * 1.9 + z * 1.3)
    const bank = fromLots < 3 ? 0.4 * ragged * Math.exp(-(((fromLots - 0.7) / 0.4) ** 2)) : 0
    // Under the asphalt it is lower, or the two would flicker when they are seen from far away.
    const under = Math.max(0, ...lots.map((lot) => Math.min(1, insideLot(lot, x, z) - 0.2)))
    return (
      GROUND -
      STEP -
      (fromLots === 0 ? 0.15 * under : 0) +
      (hills * 0.42 + 0.18) * share * level +
      bank * Math.min(1, share * 3)
    )
  }
  return {
    x0: building.x0 - beside('left', BESIDE),
    x1: building.x1 + beside('right', BESIDE),
    z0: building.z0 - beside('back', BEHIND),
    // Just behind the cut of the building, or the two would flicker.
    z1: building.z1 - 0.01,
    building,
    feet,
    soil: Math.min(deepest < GROUND - 1 ? deepest - SOIL_BELOW : SHALLOW, SHALLOW),
    path,
    lots,
    parking,
    heightAt,
  }
}

/** The height where the rock begins under a building. */
export const rockUnder = (plan: Plan): number => landOf(plan).soil

/** Places from one end to the other, with one of its own on both sides of each edge. */
function placesBetween(from: number, to: number, edges: readonly number[]): number[] {
  const count = Math.ceil((to - from) / PIECE)
  const even = Array.from({ length: count + 1 }, (_, i) => from + ((to - from) * i) / count)
  const own = edges.flatMap((it) => [it - 1e-3, it + 1e-3]).filter((it) => it > from && it < to)
  return [...even, ...own].sort((a, b) => a - b)
}

/** The place at this share of the list. */
const placeIn = (places: readonly number[], share: number): number =>
  places[Math.round(share * (places.length - 1))] ?? 0

function addGround(parts: Parts, { x0, x1, z0, z1, feet, heightAt }: Land): void {
  const columns = placesBetween(
    x0,
    x1,
    feet.flatMap(({ from, to }) => [from[0], to[0]]),
  )
  const rows = placesBetween(
    z0,
    z1,
    feet.flatMap(({ from, to }) => [from[2], to[2]]),
  )
  const middleOf = (places: readonly number[], i: number) =>
    ((places[i] ?? 0) + (places[i + 1] ?? 0)) / 2
  const isHole = (column: number, row: number) => {
    // The rows go from the front to the back, so that the surface looks up.
    const [x, z] = [middleOf(columns, column), middleOf(rows, rows.length - 2 - row)]
    return feet.some(({ from, to }) => x > from[0] && x < to[0] && z > from[2] && z < to[2])
  }
  const surface = grid(
    columns.length - 1,
    rows.length - 1,
    (u, v) => {
      const [x, z] = [placeIn(columns, u), placeIn(rows, 1 - v)]
      return [x, heightAt(x, z), z]
    },
    { isHole },
  )
  parts.add('ground', surface)
}

/** Snow or grass, topsoil, soil and rock on all sides, as in a building pit in Stockholm. */
function addStrata(parts: Parts, land: Land): void {
  const { x0, x1, z0, z1, feet, soil, heightAt } = land
  const layers = (height: number, along: number): number[] => [
    height,
    height - 0.2 - 0.05 * Math.sin(along * 2.1),
    GROUND - 0.62 + 0.12 * Math.sin(along * 0.9),
    soil + 0.4 * Math.sin(along * 0.42 + 1) * (along > x0 ? 0.7 : 1) + 0.16 * Math.sin(along * 1.7),
    LOWEST,
  ]
  const names = ['ground', 'topsoil', 'soil', 'rock'] as const
  const addSide = (
    places: readonly number[],
    at: (along: number) => readonly [x: number, z: number],
    normal: Point,
    under: (along: number) => number = () => Infinity,
  ) => {
    names.forEach((name, i) => {
      const side = grid(
        places.length - 1,
        1,
        (u, v) => {
          const along = placeIn(places, u)
          const [x, z] = at(along)
          const heights = layers(heightAt(x, z), along)
          const [layer, floor] = [v === 1 ? i : i + 1, under(along)]
          // Nothing grows under the building, so the soil begins right below its floor.
          const isCovered = floor < Infinity && layer < names.indexOf('rock')
          const height = isCovered ? floor : Math.min(heights[layer] ?? LOWEST, floor)
          return [x, height, z]
        },
        { normal },
      )
      parts.add(name, side)
    })
  }
  const front = placesBetween(
    x0,
    x1,
    feet.flatMap(({ from, to }) => [from[0], to[0]]),
  )
  addSide(
    front,
    (x) => [x, z1],
    [0, 0, 1],
    (x) =>
      Math.min(
        ...feet
          .filter(({ from, to }) => x > from[0] && x < to[0] && to[2] > z1 - 0.05)
          .map(({ from }) => from[1]),
        Infinity,
      ),
  )
  // The others are seen from the other side, so their places go the other way.
  addSide(placesBetween(-x1, -x0, []), (it) => [-it, z0], [0, 0, -1])
  addSide(placesBetween(z0, z1, []), (z) => [x0, z], [-1, 0, 0])
  addSide(placesBetween(-z1, -z0, []), (it) => [x1, -it], [1, 0, 0])
}

/** Stones in the soil, where it is cut. */
function addBoulders(parts: Parts, { x0, x1, z0, z1, building, soil }: Land): void {
  const random = randomFrom(5)
  const isFree = (y: number) => y > soil + 0.5 && y < GROUND - 0.9
  for (let i = 0; i < 54; i++) {
    const isLeft = random() > 0.5
    const x = isLeft ? random(x0 + 0.6, building.x0 - 0.6) : random(building.x1 + 0.6, x1 - 0.6)
    const y = random(soil + 0.4, GROUND - 0.8)
    const size = random(0.08, 0.3)
    const turn: Point = [random(0, 3), random(0, 3), random(0, 3)]
    // The pipes and cables lie at these heights.
    const isInTheWay = Object.values(SERVICES).some(
      ({ depth }) => Math.abs(y - GROUND + depth) < size + 0.25,
    )
    if (!isFree(y) || isInTheWay) continue
    const stone = new IcosahedronGeometry(size, 1).scale(1.4, 1, 0.8)
    parts.add('rock', stone, [x, y, z1 - size * 0.45], turn)
  }
  for (let i = 0; i < 26; i++) {
    const [z, y, size] = [
      random(z0 + 1, z1 - 1),
      random(soil + 0.4, GROUND - 0.8),
      random(0.1, 0.3),
    ]
    const [isLeft, turn] = [random() > 0.5, random(0, 3)]
    if (!isFree(y)) continue
    const stone = new IcosahedronGeometry(size, 1).scale(0.8, 1, 1.4)
    const x = isLeft ? x0 + size * 0.45 : x1 - size * 0.45
    parts.add('rock', stone, [x, y, z], [turn, 0, 0])
  }
}

interface Line {
  /** Metres below the ground. */
  depth: number
  radius: number
  material: MaterialName
}

/** What comes in through the ground, and on which side. */
const SERVICES = {
  supply: { depth: 1.5, radius: 0.13, material: 'red' },
  return: { depth: 1.95, radius: 0.13, material: 'blue' },
  electricity: { depth: 0.95, radius: 0.055, material: 'ochre' },
  water: { depth: 1.75, radius: 0.075, material: 'green' },
} as const satisfies Record<string, Line>

/** Pipes and cables along the cut, half out of the soil, up to the basement or under the floor. */
function addServices(
  parts: Parts,
  { x0, x1, z1, building, feet }: Land,
  services: Plan['exterior']['surroundings']['services'],
): void {
  const pits = feet.filter(({ from, to }) => from[1] < GROUND - 1 && to[2] > z1 - 0.05)
  const left = pits.toSorted((a, b) => a.from[0] - b.from[0])[0]
  const right = pits.toSorted((a, b) => b.to[0] - a.to[0])[0]
  const addLine = ({ depth, radius, material }: Line, isLeft: boolean) => {
    const y = GROUND - depth
    const edge = isLeft ? x0 : x1
    const pit = isLeft ? left : right
    const isInPit = pit !== undefined && pit.from[1] < y - radius
    const inwards = isLeft ? 1 : -1
    const end = isInPit
      ? (isLeft ? pit.from[0] : pit.to[0]) + inwards * 0.5
      : (isLeft ? building.x0 : building.x1) + inwards * (0.8 + radius * 4)
    const route: Point[] = [
      [edge, y, z1],
      [end, y, z1],
    ]
    // Without a basement there, it goes up into the floor.
    if (!isInPit) route.push([end, GROUND - 0.2, z1])
    parts.add(material, pipe(route, radius, radius * 4))
    if (!isInPit) return
    // The sleeve in the wall
    const sleeve = cylinder(radius + 0.05, 0.5, 24)
    const wall = (isLeft ? pit.from[0] : pit.to[0]) + inwards * 0.17
    parts.add('dark', sleeve, [wall, y, z1], [0, 0, Math.PI / 2])
  }
  if (services.includes('district-heating')) {
    addLine(SERVICES.supply, true)
    addLine(SERVICES.return, true)
  }
  if (services.includes('electricity')) addLine(SERVICES.electricity, false)
  if (services.includes('water')) addLine(SERVICES.water, false)
}

const PATH_WIDTH = 2.6

interface Path {
  middle: number
  width: number
  /** Where it begins, at the outside of the wall. */
  at: number
  isAlongX: boolean
  /** Which way it goes from there. */
  out: 1 | -1
}

function pathOf({ side, from, to, at }: EntrancePlan): Path {
  return {
    middle: (from + to) / 2,
    width: Math.min(PATH_WIDTH, to - from),
    at,
    isAlongX: side === 'left' || side === 'right',
    out: side === 'right' || side === 'front' ? 1 : -1,
  }
}

/** How far a place is from the path. It is 0 on it. */
function awayFromPath({ isAlongX, out, at, middle, width }: Path, x: number, z: number): number {
  const [along, across] = isAlongX ? [x, z] : [z, x]
  const before = Math.max(0, -out * (along - at))
  return Math.hypot(before, Math.max(0, Math.abs(across - middle) - width / 2))
}

function addPath(parts: Parts, land: Land, { middle, width, at, isAlongX, out }: Path): void {
  const end = isAlongX ? (out > 0 ? land.x1 : land.x0) : land.z0
  const [low, high] = [Math.min(at, end), Math.max(at, end)]
  const [from, to] = [middle - width / 2, middle + width / 2]
  const [bottom, top] = [GROUND - STEP - 0.05, GROUND - 0.012]
  // Slabs, with a little room between them.
  const count = Math.round((high - low) / 1.2)
  for (let i = 0; i < count; i++) {
    const a = low + ((high - low) * i) / count + 0.012
    const b = low + ((high - low) * (i + 1)) / count - (i === count - 1 && out > 0 ? 0 : 0.012)
    fill(
      parts,
      'concrete',
      isAlongX
        ? { from: [a, bottom, from], to: [b, top, to] }
        : { from: [from, bottom, a], to: [to, top, b] },
    )
  }
}

const LAMP = { height: 4.6, radius: 0.3 }
/** From the wall outwards, and across from the middle of the path. As in the 3D design. */
const LAMPS_AT_PATH = [
  [4.7, -2.4],
  [9.2, 2.6],
] as const

/** Where the lamps stand: two along the path, and one on the other side of the building. */
function lampsOf(land: Land): Point[] {
  const { building, heightAt } = land
  const { middle, isAlongX, out, at } = land.path ?? {
    middle: building.z1 - 5,
    isAlongX: true,
    out: -1,
    at: building.x0,
  }
  const places = LAMPS_AT_PATH.map(([away, across]) => {
    const [along, beside] = [at + out * away, middle + across]
    return isAlongX ? ([along, beside] as const) : ([beside, along] as const)
  })
  const isRight = isAlongX && out > 0
  const far = Math.max(building.z0 - 3, building.z1 - 15)
  places.push([isRight ? building.x0 - 4.2 : building.x1 + 4.2, far])
  return places.map(([x, z]) => {
    const inside = Math.min(land.z1 - 0.6, Math.max(land.z0 + 0.6, z))
    return [x, heightAt(x, inside), inside]
  })
}

/** One more on the side without the car park, where lorries turn. */
function yardLamps({ building, lots, parking, heightAt }: Land): Point[] {
  const yard = parking ? lots[1] : lots[0]
  if (!yard) return []
  const x = yard.x0 < building.x0 ? yard.x0 - 0.4 : yard.x1 + 0.4
  const z = yard.z0 + 1.5
  return [[x, heightAt(x, z), z]]
}

function addStreetLamp(parts: Parts, [x, y, z]: Point): void {
  const { height, radius } = LAMP
  parts.add('frame', cylinder(0.055, height, 12, 0.04), [x, y + height / 2, z])
  parts.add('frame', cylinder(0.1, 0.35, 12), [x, y + 0.17, z])
  parts.add('roofing', cylinder(radius, 0.08, 28, radius * 0.8), [x, y + height + 0.03, z])
  parts.add('street', cylinder(radius * 0.8, 0.03, 28), [x, y + height - 0.03, z])
}

/** From one tree to the next. */
const TREE_SPACING = 4.6

/** Trees on both sides and behind, and never in front of the entrance or a lamp. */
function addTrees(
  trees: Pieces,
  land: Land,
  kinds: Plan['exterior']['surroundings']['trees'],
  lamps: readonly Point[],
): void {
  if (kinds === 'none') return
  const { x0, x1, z0, z1, building, heightAt } = land
  const random = randomFrom(7)
  const planted: [number, number][] = lamps.map(([x, , z]) => [x, z])
  const plant = (isSpruce: boolean, x: number, z: number, size: number, clear: number) => {
    if (x < x0 + 1 || x > x1 - 1 || z < z0 + 1 || z > z1 - 1) return
    const isOnPath = land.path !== null && awayFromPath(land.path, x, z) < (isSpruce ? 1.6 : 0.9)
    const isOnLot = land.lots.some((lot) => awayFromLot(lot, x, z) < (isSpruce ? 1.8 : 0.8))
    if (isOnPath || isOnLot || planted.some(([a, b]) => Math.hypot(a - x, b - z) < clear)) return
    planted.push([x, z])
    const all = isSpruce ? spruces : birches
    const piece = all[planted.length % all.length]
    if (piece) trees.add(piece, [x, heightAt(x, z) - 0.04, z], random(0, 6.28), size)
  }
  const [hasSpruces, hasBirches] = [kinds !== 'birch', kinds !== 'spruce']
  // Birches stand closer to the building, because one can see through them.
  if (hasBirches) {
    for (const [away, behind] of [
      [2.9, 12.4],
      [6.5, 8.9],
      [4.3, 1.9],
      [8.8, 4.6],
    ] as const) {
      plant(false, building.x0 - away, z1 - behind, random(0.9, 1.15), 1.8)
    }
    for (const [away, behind] of [
      [3.1, 4.4],
      [7.3, 2.8],
      [5.4, 8.2],
    ] as const) {
      plant(false, building.x1 + away, z1 - behind, random(0.9, 1.15), 1.8)
    }
  }
  const rows = Math.floor((z1 - z0 - 8) / TREE_SPACING)
  for (let i = 0; i <= rows; i++) {
    const behind = 7.5 + i * TREE_SPACING
    for (const side of [-1, 1] as const) {
      const wall = side < 0 ? building.x0 : building.x1
      const x = wall + side * random(6.8, 10.6)
      plant(hasSpruces, x, z1 - behind + random(-1, 1), random(1.05, 1.65), 2.6)
    }
  }
  const columns = Math.floor((x1 - x0 - 4) / TREE_SPACING)
  for (let i = 0; i <= columns; i++) {
    const x = x0 + 3 + i * TREE_SPACING + random(-1, 1)
    plant(hasSpruces, x, building.z0 - random(6.2, 13.2), random(1.15, 1.75), 2.8)
  }
}

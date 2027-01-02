import { Box3, Mesh, MeshStandardNodeMaterial, type Object3D, Vector3 } from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import connectionsFile from '../../../templates/office/connections.json'
import equipmentFile from '../../../templates/office/equipment.json'
import roomsFile from '../../../templates/office/rooms.json'
import { lampsAt, lightIn } from '../../src/renderer/building/light'
import {
  behindBreaker,
  breakersIn,
  hasVoltage,
  powerInto,
  powerIntoBuilding,
} from '../../src/renderer/equipment/electricity'
import { Installation } from '../../src/renderer/equipment/installation'
import type { Readings } from '../../src/renderer/equipment/model'
import { TYPES } from '../../src/renderer/equipment/type'
import { lookOfPower, streamsOf } from '../../src/renderer/flows/streams'
import type { Materials } from '../../src/renderer/scene/materials'
import {
  type Building,
  firstMoment,
  nextMoment,
  type StateMessage,
} from '../../src/renderer/state/building'
import { breakerSwitches } from '../../src/renderer/ui/details/controls'
import { equipmentInWords, headline } from '../../src/renderer/ui/details/equipment'
import { statusOf } from '../../src/renderer/ui/details/status'
import { equipmentIn, systemsOf } from '../../src/renderer/ui/systems'
import { tagsOf } from '../../src/renderer/ui/labels'
import { tripsInWords } from '../../src/renderer/ui/trips'
import type { ElectricFlow, Model, PointValues } from '../../src/shared/api'

const shared = new MeshStandardNodeMaterial()
const materials = new Proxy({} as Materials, { get: () => shared })

const [BOARD, FLOOR] = ['main-board-1', 'floor-board-2']
/** The breaker in the main board for all of floor 2. */
const FLOOR_BREAKER = `${BOARD}/breaker-6`

const equipment = equipmentFile.equipment as unknown as Model['equipment']
const breakers = equipment.flatMap(({ id, type }) => {
  const found = TYPES[type]
  return found ? breakersIn(found, id) : []
})
const model = {
  name: 'Office',
  start: '2026-01-12T00:00:00',
  rooms: roomsFile.rooms,
  equipment,
  connections: connectionsFile.connections,
  points: breakers.map(({ point }) => ({ id: point, kind: 'physical' })),
} as unknown as Model

const flow = (power: number, volts = 231): ElectricFlow => ({
  power,
  voltages: [volts, volts, volts],
  currents: [power * 1.5, power * 1.5, power * 1.5],
})

const DEAD = flow(0, 0)
/** What the lamps of each room take at noon, in kW, by the cable that brings it. */
const LAMPS = {
  'lighting-1-cable': flow(0.875),
  'lighting-2-cable': flow(0.31),
  'lighting-3-cable': flow(0.25),
  'lighting-4-cable': flow(0.1),
}
const AT_WORK = {
  'main-board-1-cable': flow(6),
  'floor-board-2-cable': flow(2.5),
  'main-board-1/main-breaker': flow(6),
  'main-board-1/breaker-6': flow(2.5),
  'floor-board-2/main-breaker': flow(2.5),
  'floor-board-2/meter': flow(2.5),
  ...LAMPS,
}
/** The same when the breaker of floor 2 is open. It still has voltage before it. */
const FLOOR_OFF = {
  'main-board-1-cable': flow(3.5),
  'main-board-1/breaker-6': flow(0),
  'floor-board-2-cable': DEAD,
  'floor-board-2/main-breaker': DEAD,
  'floor-board-2/meter': DEAD,
  'lighting-1-cable': DEAD,
  'lighting-2-cable': DEAD,
  'lighting-3-cable': DEAD,
}

const closed = Object.fromEntries(
  breakers.map(({ point }): [string, PointValues] => [point, { true_value: true }]),
)
const message = {
  type: 'state',
  time: '2026-01-12T12:00:00',
  seconds: 43_200,
  weather: { time: '2026-01-12T12:00:00', wind_speed: 0 },
  programs: [],
  silent: [],
  mode: { type: 'live' },
  points: closed,
  activity: [],
  electricity: AT_WORK,
} as unknown as StateMessage

const atWork = firstMoment(model, message)
const without = ['room-unit-1', 'room-unit-2', 'room-unit-3', FLOOR, 'sockets-1']
const floorOff = nextMoment(atWork, {
  ...message,
  points: { [FLOOR_BREAKER]: { true_value: false } },
  electricity: FLOOR_OFF,
  without_power: without,
})
const tripped = nextMoment(floorOff, { ...message, points: {}, tripped: [FLOOR_BREAKER] })

function installationOf(building: Building): Installation {
  const installation = new Installation(materials)
  installation.build(building.model)
  const readings: Readings = {
    number: () => undefined,
    isOn: (point) => building.points.get(point)?.true_value === true,
    hasPower: (id) => !building.withoutPower.has(id),
    electricity: (id) => building.electricity.get(id),
    hasTripped: (point) => building.tripped.has(point),
    light: (id) => lampsAt(building, id),
  }
  // Long enough for everything that moves to get there
  for (let i = 0; i < 10; i++) installation.update(readings, 0.13)
  return installation
}

describe('the pulses', () => {
  it('are as strong as the power says, for two loads', () => {
    const [small, large] = [lookOfPower(0.3), lookOfPower(6)]
    expect(small.strength).toBeGreaterThan(0)
    expect(large.strength).toBeGreaterThan(1.5 * small.strength)
    // They are a symbol, so all of them are as fast.
    expect(large.speed).toBe(small.speed)
    // A larger load is never weaker, up to the strongest that is shown.
    const strengths = [0.001, 0.01, 0.1, 1, 5, 10, 50].map((it) => lookOfPower(it).strength)
    expect(strengths).toEqual(strengths.toSorted((a, b) => a - b))
    expect(strengths.at(-1)).toBe(1)
  })

  it('go the way that the power goes', () => {
    expect(lookOfPower(2).speed).toBeGreaterThan(0)
    expect(lookOfPower(-2)).toEqual({ ...lookOfPower(2), speed: -lookOfPower(2).speed })
  })

  it('are gone in a dead cable', () => {
    expect(lookOfPower(0)).toEqual({ speed: 0, strength: 0 })
  })

  it('have a way along every cable, from the switchboard to the load', () => {
    const { connections, waysThroughParts, all } = installationOf(atWork)
    if (!connections) throw new Error('Nothing was built')
    const streams = streamsOf(connections.ways, waysThroughParts, model.rooms)
    const cables = model.connections.filter(({ medium }) => medium === 'electricity')
    expect(cables.length).toBeGreaterThan(10)
    for (const { id, from, to } of cables) {
      const [stream, ...others] = streams.filter((it) => it.flow === id)
      expect(others).toEqual([])
      expect(stream?.medium).toBe('electricity')
      const ends = [stream?.route[0], stream?.route.at(-1)]
      ;[from, to].forEach((end, i) => {
        const bounds = all
          .find((it) => it.id === end.id)
          ?.bounds.clone()
          .expandByScalar(0.35)
        const [x = 0, y = 0, z = 0] = ends[i] ?? []
        const inside = bounds?.distanceToPoint({ x, y, z } as never)
        expect(inside, `${id} at ${end.id}`).toBe(0)
      })
    }
  })
})

describe('a breaker', () => {
  /** The board alone, because the way of every pipe and cable in the office takes long to find. */
  const alone = { ...model, equipment: equipment.filter(({ id }) => id === BOARD), connections: [] }
  const handle = (building: Building): Object3D => {
    const board = installationOf({ ...building, model: alone }).get(BOARD)?.object
    const found = board?.getObjectByName('breaker-6')
    if (!found) throw new Error('The breaker has no handle')
    return found
  }
  const flag = (building: Building) => handle(building).parent?.getObjectByName('flag')?.visible
  const lamp = (building: Building): number => {
    const signal: unknown = handle(building).parent?.getObjectByName('lamp')?.userData['signal']
    return (signal as { getHex(): number }).getHex()
  }

  it('that tripped looks different from one that a hand has opened', () => {
    const angles = [atWork, tripped, floorOff].map((it) => handle(it).rotation.x)
    // Its handle stops between on and off, and a flag comes out.
    expect(angles).toEqual(angles.toSorted((a, b) => a - b))
    expect((angles[1] ?? 0) - (angles[0] ?? 0)).toBeGreaterThan(0.3)
    expect((angles[2] ?? 0) - (angles[1] ?? 0)).toBeGreaterThan(0.3)
    expect([atWork, floorOff, tripped].map(flag)).toEqual([false, false, true])
    // It tells a state, so it is not left out as soon as other small things that move.
    const marks = handle(tripped).parent?.getObjectByName('flag')?.children ?? []
    expect(marks.map(({ userData }) => userData['seenFromAfar'] === true)).toEqual([true])
    expect(lamp(atWork)).not.toBe(lamp(floorOff))
    expect(lamp(floorOff)).not.toBe(lamp(tripped))
  })

  it('that tripped is said to be so in the panel too', () => {
    const noteOf = (building: Building) =>
      breakerSwitches(building, BOARD).find(({ id }) => id === FLOOR_BREAKER)
    expect(noteOf(atWork)).toMatchObject({
      name: 'Floor board 2',
      isOn: true,
      note: 'Group 6, 2.5 kW',
    })
    expect(noteOf(floorOff)).toMatchObject({ isOn: false, mark: 'open' })
    expect(noteOf(tripped)).toMatchObject({ isOn: false, mark: 'tripped' })
    expect(noteOf(floorOff)?.note).not.toBe(noteOf(tripped)?.note)
    expect(statusOf(atWork, BOARD).light).toBe('good')
    expect(statusOf(floorOff, BOARD)).toEqual({ light: 'warn', text: 'A breaker is open' })
    expect(statusOf(tripped, BOARD)).toEqual({ light: 'bad', text: 'A breaker tripped' })
  })

  it('has everything behind it that gets its power only from there', () => {
    const breaker = breakers.find(({ point }) => point === FLOOR_BREAKER)
    if (!breaker) throw new Error('There is no such breaker')
    const ids = behindBreaker(model, BOARD, breaker).map(({ id }) => id)
    expect(ids).toEqual(expect.arrayContaining([...without, 'lighting-1', 'lighting-3']))
    for (const other of ['lighting-4', 'room-unit-4', 'ahu-1']) expect(ids).not.toContain(other)
  })

  it('says what stops when it opens, and what has power again', () => {
    const it6 = (building: Building) =>
      breakerSwitches(building, BOARD).find(({ id }) => id === FLOOR_BREAKER)
    const opens = it6(atWork)?.hint?.(false).text
    expect(opens).toContain('Open office 2, Meeting room and Quiet room go dark.')
    // The other two are the dampers for the supply air and those for the extract air.
    expect(opens).toContain('3 room units, Floor board 2 and 2 more stop')
    expect(it6(floorOff)?.hint?.(true).text).toContain('have power again')
    // One with nothing behind it, as before the dry cooler came
    const connections = model.connections.filter(({ id }) => id !== 'dry-cooler-1-cable')
    const before = { ...atWork, model: { ...model, connections } }
    const free = breakerSwitches(before, BOARD).find(({ note }) => note === 'Nothing connected')
    expect(free?.hint?.(false).text).toContain('Nothing is connected behind it.')
    // One in the floor board, which has no power itself
    const [main] = breakerSwitches(floorOff, FLOOR)
    expect(main?.name).toBe('Main breaker')
    expect(main?.hint?.(true).text).toContain('no power comes to it')
  })

  it('is told of when it trips by itself, but only once', () => {
    expect(tripsInWords(tripped, floorOff.tripped)).toContain(
      'Main switchboard breaker 6 has tripped: too much current passed it. Open office 2,',
    )
    const both = {
      ...tripped,
      tripped: new Set([FLOOR_BREAKER, `${FLOOR}/main-breaker`]),
    }
    const text = tripsInWords(both, floorOff.tripped)
    expect(text).toContain('breaker 6 and Floor board 2 main breaker have tripped')
    expect(text.match(/go dark/g)).toHaveLength(1)
    expect(tripsInWords(tripped, tripped.tripped)).toBe('')
    expect(tripsInWords(floorOff, atWork.tripped)).toBe('')
  })

  it('has its command in the panel', () => {
    const [main, ...others] = breakerSwitches(atWork, BOARD)
    expect(main?.command(false)).toEqual({
      type: 'change-physically',
      point: `${BOARD}/main-breaker`,
      value: false,
    })
    expect(others.map(({ id }) => id)).not.toContain(main?.id)
  })
})

describe('the lamps of a room', () => {
  const level = (building: Building, id: string) => {
    const room = model.rooms.find((it) => it.id === id)
    if (!room) throw new Error(`There is no ${id}`)
    return lightIn(building, room)
  }

  it('follow the power that the core has calculated', () => {
    const full = level(atWork, 'open-office-2').lamps
    expect(full).toBeGreaterThan(0.5)
    const half = nextMoment(atWork, {
      ...message,
      electricity: { 'lighting-1-cable': flow(0.875 / 2) },
    })
    expect(level(half, 'open-office-2').lamps).toBeCloseTo(full / 2, 1)
    expect(level(half, 'meeting-room')).toEqual(level(atWork, 'meeting-room'))
  })

  it('go dark behind an open breaker, with the screens, and nowhere else', () => {
    expect(level(floorOff, 'open-office-2')).toEqual({ lamps: 0, screens: 0 })
    expect(level(floorOff, 'server-room').lamps).toBeGreaterThan(0)
    expect(level(floorOff, 'server-room').screens).toBe(1)
  })

  it('go dark in every room when the main breaker is open, also where no lamps are described', () => {
    const all = model.equipment.filter(({ type }) => TYPES[type]?.power).map(({ id }) => id)
    const cables = model.connections.filter(({ medium }) => medium === 'electricity')
    const mainOff = nextMoment(atWork, {
      ...message,
      points: { [`${BOARD}/main-breaker`]: { true_value: false } },
      electricity: Object.fromEntries(cables.map(({ id }) => [id, DEAD])),
      without_power: all,
    })
    expect(level(atWork, 'electrical-room')).toEqual({ lamps: 1, screens: 1 })
    expect(level(atWork, 'district-heating-room')).toEqual({ lamps: 1, screens: 1 })
    for (const { id } of model.rooms) {
      expect(level(mainOff, id), id).toEqual({ lamps: 0, screens: 0 })
    }
    // Only the floor is dark behind its own breaker.
    expect(level(floorOff, 'electrical-room').lamps).toBe(1)
  })

  it('follow the time of the day in a building without electricity', () => {
    const plain = { ...atWork, electricity: new Map<string, ElectricFlow>() }
    expect(level(plain, 'open-office-2')).toEqual({ lamps: 1, screens: 1 })
    const night = { ...plain, time: '2026-01-12T03:00:00' }
    expect(level(night, 'open-office-2')).toEqual({ lamps: 0, screens: 0 })
  })
})

describe('equipment without power', () => {
  it('is dark in the picture, and says so in the panel', () => {
    const seen = installationOf(floorOff).describe()
    expect(seen).toContain('Room unit, open office 2: dark, no power.')
    expect(seen).not.toMatch(/Room unit, district heating room[^.]*no power/)
    expect(seen).toContain('Lighting, open office 2: dark')
    expect(statusOf(floorOff, 'room-unit-1')).toEqual({ light: 'bad', text: 'No power' })
    expect(headline(floorOff, 'room-unit-1')).toBe('No power')
  })
})

describe('the name tags of the electricity', () => {
  const measured = {
    ...model,
    points: [BOARD, FLOOR, 'energy-meter-1'].map((id) => ({
      id: `${id}/power`,
      kind: 'network',
      range: { unit: 'kW' },
    })),
  } as unknown as Model
  const building: Building = {
    ...atWork,
    model: measured,
    points: new Map([
      [`${BOARD}/power`, { measured: 6.02 }],
      [`${FLOOR}/power`, { measured: 2.5 }],
    ]),
    electricity: new Map([
      ...atWork.electricity,
      ['ahu-1-cable', flow(0.6)],
      ['energy-meter-1-cable', flow(1.2)],
    ]),
  }
  const tags = (hovered: string | null = null) =>
    tagsOf(building, 'el', null, hovered === null ? null : { kind: 'equipment', id: hovered })

  it('are on the boards first, and then on what takes most', () => {
    const all = tags().map(({ id, value }) => `${id}: ${value}`)
    expect(all.filter((it) => !it.endsWith(': 0 W'))).toEqual([
      `${BOARD}: 6.0 kW`,
      `${FLOOR}: 2.5 kW`,
      'energy-meter-1: 1.2 kW',
      'ahu-1: 0.6 kW',
    ])
    // A board has its name also when nothing takes power from it.
    expect(all.indexOf('floor-board-1: 0 W')).toBe(2)
  })

  it('leave out the rooms and small devices, but not what is under the pointer', () => {
    expect(tags('lighting-1').map(({ id }) => id)).toEqual([
      'lighting-1',
      ...tags().map((it) => it.id),
    ])
  })
})

describe('the power', () => {
  it('is that of the cables that come to equipment, and to the building', () => {
    expect(powerInto(atWork, FLOOR)).toBe(2.5)
    expect(powerInto(floorOff, FLOOR)).toBe(0)
    expect(powerIntoBuilding(atWork)).toBe(6)
    expect(systemsOf(atWork).find(({ id }) => id === 'el')?.value).toBe('6.0 kW')
    expect(equipmentIn(atWork, 'el')).toEqual(
      expect.arrayContaining([BOARD, FLOOR, 'lighting-1', 'sockets-4', 'electricity-supply-1']),
    )
    expect(equipmentIn(atWork, 'el')).not.toContain('radiator-1')
  })

  it('has its voltage and its current in each phase in the panel of a board', () => {
    const facts = equipmentInWords(atWork, FLOOR)?.facts
    expect(facts).toContainEqual({
      id: 'voltage',
      name: 'Voltage L1 / L2 / L3',
      value: '231 / 231 / 231 V',
    })
    expect(facts?.find(({ id }) => id === 'current')?.value).toBe('3.8 / 3.8 / 3.8 A')
    expect(headline(atWork, 'lighting-1')).toBe('0.9 kW')
  })

  it('has voltage only where there is enough to use', () => {
    expect([flow(0), DEAD, undefined].map(hasVoltage)).toEqual([true, false, false])
  })
})

describe('the fixed parts of the equipment that are drawn together', () => {
  const installation = installationOf(atWork)
  const joined = installation.join()
  const parts = joined.flatMap((it) => it.parts)
  /** Whether it can move or disappear by itself, or stands in something that can. A front only fades. */
  const isApart = (object: Object3D | null): boolean => {
    if (object === null) return false
    const { apart, still } = object.userData
    return (apart === true && still !== true) || isApart(object.parent)
  }

  it('are none of those that move or disappear by themselves', () => {
    expect(parts.length).toBeGreaterThan(100)
    expect(new Set(parts).size).toBe(parts.length)
    expect(parts.filter(isApart)).toEqual([])
    // There are such parts in the switchboards and the fans, so the check has something to find.
    const apart: Object3D[] = []
    installation.object.traverse((it) => {
      if (it instanceof Mesh && isApart(it)) apart.push(it)
    })
    expect(apart.length).toBeGreaterThan(20)
  })

  it('stay where they are while everything else moves on', () => {
    const places = () => {
      return parts.map((it) => {
        it.updateWorldMatrix(true, false)
        return it.matrixWorld.toArray()
      })
    }
    const before = places()
    installation.update(
      { number: () => 73, isOn: () => true, hasPower: () => true, electricity: () => flow(3) },
      0.4,
    )
    expect(places()).toEqual(before)
    expect(parts.every(({ visible }) => visible)).toBe(true)
  })

  it('look like one mesh in the same place, that is not in the picture yet', () => {
    for (const { one, parts: its } of joined) {
      const together = new Box3()
      for (const it of its) {
        it.updateWorldMatrix(true, false)
        const { position } = it.geometry.attributes
        if (!position) continue
        const corner = new Vector3()
        for (let i = 0; i < position.count; i++) {
          together.expandByPoint(
            corner.fromBufferAttribute(position, i).applyMatrix4(it.matrixWorld),
          )
        }
      }
      one.geometry.computeBoundingBox()
      const { min, max } = one.geometry.boundingBox ?? new Box3()
      expect(min.distanceTo(together.min)).toBeLessThan(0.001)
      expect(max.distanceTo(together.max)).toBeLessThan(0.001)
      expect(one.geometry.attributes['position']?.count).toBe(
        its.reduce((sum, it) => sum + (it.geometry.attributes['position']?.count ?? 0), 0),
      )
      expect(one.visible).toBe(false)
    }
  })
})

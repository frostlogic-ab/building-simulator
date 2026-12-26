import { Color, MeshStandardNodeMaterial } from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import connectionsFile from '../../../templates/office/connections.json'
import constructionsFile from '../../../templates/office/constructions.json'
import equipmentFile from '../../../templates/office/equipment.json'
import roomsFile from '../../../templates/office/rooms.json'
import { addPipe, insulationOf, pointOf, routeOnStage } from '../../src/renderer/building/routes'
import { createEquipment, Installation } from '../../src/renderer/equipment/installation'
import { TYPES } from '../../src/renderer/equipment/type'
import { cssColour } from '../../src/renderer/flows/scales'
import {
  colourFalling,
  colourRising,
  colourStream,
  lookOfRising,
  type Stream,
  streamsOf,
} from '../../src/renderer/flows/streams'
import { Parts, type Point } from '../../src/renderer/scene/geometry'
import type { Materials } from '../../src/renderer/scene/materials'
import type { Connection, Construction, Equipment, Flow, Room } from '../../src/shared/api'

const shared = new MeshStandardNodeMaterial()
const materials = new Proxy({} as Materials, { get: () => shared })

const office = {
  equipment: equipmentFile.equipment as unknown as Equipment[],
  connections: connectionsFile.connections as unknown as Connection[],
  rooms: roomsFile.rooms as unknown as Room[],
  constructions: constructionsFile.constructions as unknown as Construction[],
}

function build(model: typeof office = office) {
  const installation = new Installation(materials)
  installation.build(model)
  const { connections, waysThroughParts } = installation
  if (!connections) throw new Error('Nothing was built')
  return {
    installation,
    ways: connections.ways,
    streams: streamsOf(connections.ways, waysThroughParts, model.rooms),
  }
}

const built = build()
const waterPipes = office.connections.filter(({ medium }) => medium === 'water')

const apart = (a: Point | undefined, b: Point | undefined) =>
  a && b ? Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]) : Infinity

const portOf = (installation: Installation, { id, port }: Connection['from']) => {
  const found = installation.get(id)?.ports[port]
  if (!found) throw new Error(`${id} has no port ${port}`)
  return found
}

describe('the routes in the office', () => {
  it('are there for every water pipe', () => {
    expect(waterPipes.length).toBeGreaterThan(20)
    for (const { id, route } of waterPipes) expect(route?.length, id).toBeGreaterThan(1)
  })

  it.each(waterPipes.map((it) => [it.id, it] as const))(
    'start and end at the ports of %s',
    (id, connection) => {
      const [from, to] = [connection.from, connection.to].map((end) =>
        portOf(built.installation, end),
      )
      // As the building file has it, to the millimetre that is written there
      const written = (connection.route ?? []).map(pointOf)
      expect(apart(written.at(0), from?.at)).toBeLessThan(0.002)
      expect(apart(written.at(-1), to?.at)).toBeLessThan(0.002)
      // As it is drawn, and as the water moves along it
      const drawn = built.ways.get(id)?.route ?? []
      expect(apart(drawn.at(0), from?.at)).toBeLessThan(1e-6)
      expect(apart(drawn.at(-1), to?.at)).toBeLessThan(1e-6)
      expect(built.streams.find(({ flow }) => flow === id)?.route).toEqual(drawn)
    },
  )

  it('go along the walls and the floors, without a slanting pipe', () => {
    for (const { id, route = [] } of office.connections) {
      const points = route.map(pointOf)
      points.slice(1).forEach((to, i) => {
        const moved = to.filter((value, axis) => Math.abs(value - (points[i]?.[axis] ?? 0)) > 0.002)
        expect(moved.length, `${id}, piece ${String(i + 1)}`).toBe(1)
      })
    }
  })

  it('still reach a radiator that has moved', () => {
    const moved = office.equipment.map((it) =>
      it.id === 'radiator-1' ? { ...it, position: { ...it.position, x_m: 6.1 } } : it,
    )
    const { installation, ways } = build({ ...office, equipment: moved })
    for (const id of ['radiator-1-supply-pipe', 'radiator-1-return-pipe']) {
      const connection = office.connections.find((it) => it.id === id)
      if (!connection) throw new Error(`There is no ${id}`)
      const route = ways.get(id)?.route
      expect(apart(route?.at(0), portOf(installation, connection.from).at)).toBeLessThan(1e-6)
      expect(apart(route?.at(-1), portOf(installation, connection.to).at)).toBeLessThan(1e-6)
    }
  })

  it('bring the district heating from the ground outside to the building', () => {
    const way = built.installation.waysThroughParts.get('district-heating-1/network/water')
    const [back, forth] = way?.branches ?? []
    const [supply, returned] = ['supply', 'return'].map((port) =>
      portOf(built.installation, { id: 'district-heating-1', port }),
    )
    for (const [far, near, port] of [
      [back?.route.at(-1), back?.route.at(0), returned],
      [forth?.route.at(0), forth?.route.at(-1), supply],
    ] as const) {
      expect(far?.[0]).toBeLessThan(-10)
      expect(far?.[1]).toBeLessThan(-1)
      expect(apart(near, port?.at)).toBeLessThan(0.5)
    }
  })
})

describe('a route', () => {
  it('leaves out what is not a bend', () => {
    const route = [0, 1, 2].map((x_m) => ({ x_m, y_m: 0, z_m: 1 }))
    const line = routeOnStage([...route, { x_m: 2, y_m: 3, z_m: 1 }], undefined, undefined)
    expect(line.map((point) => point.map((value) => value + 0))).toEqual([
      [0, 1, 0],
      [2, 1, 0],
      [2, 1, -3],
    ])
  })

  it('begins at the port without a new corner, when that is beside the route', () => {
    const route = [
      { x_m: 1, y_m: 0.1, z_m: 0.15 },
      { x_m: 1, y_m: 0.1, z_m: 0.01 },
      { x_m: 1, y_m: 0.01, z_m: 0.01 },
      { x_m: 5, y_m: 0.01, z_m: 0.01 },
    ]
    const port = { at: [0.9, 0.6, -0.12], towards: [0, -1, 0] } as const
    expect(routeOnStage(route, port, undefined)).toEqual([
      [0.9, 0.6, -0.12],
      [0.9, 0.01, -0.12],
      [0.9, 0.01, -0.01],
      [5, 0.01, -0.01],
    ])
    // Out of its side, it goes straight at first.
    const aside = { at: [0.7, 0.6, -0.1], towards: [1, 0, 0] } as const
    expect(routeOnStage(route, aside, undefined).slice(0, 3)).toEqual([
      [0.7, 0.6, -0.1],
      [0.85, 0.6, -0.1],
      [0.85, 0.01, -0.1],
    ])
  })

  it('reaches both of its ends when it is straight', () => {
    const straight = [
      { x_m: 0, y_m: 0, z_m: 0 },
      { x_m: 3, y_m: 0, z_m: 0 },
    ]
    const port = { at: [0, 0.2, 0], towards: [1, 0, 0] } as const
    const line = routeOnStage(straight, port, undefined)
    expect(line.map((point) => point.map((value) => value + 0))).toEqual([
      [0, 0.2, 0],
      [3, 0.2, 0],
      [3, 0, 0],
    ])
  })

  it('does not go back along itself', () => {
    const line = routeOnStage(
      [
        { x_m: 0, y_m: 0, z_m: 1 },
        { x_m: 0, y_m: 0, z_m: 0 },
        { x_m: 3, y_m: 0, z_m: 0 },
        { x_m: 2, y_m: 0, z_m: 0 },
        { x_m: 2, y_m: 0, z_m: 1 },
      ],
      undefined,
      undefined,
    )
    expect(line.map((point) => point.map((value) => value + 0))).toEqual([
      [0, 1, 0],
      [0, 0, 0],
      [2, 0, 0],
      [2, 1, 0],
    ])
  })

  it('has insulation around a pipe that is not thin, and clips', () => {
    const straight: Point[] = [
      [0, 0, 0],
      [5, 0, 0],
    ]
    const drawn = (radius: number) => {
      const used: string[] = []
      const parts = new Parts()
      const add = parts.add.bind(parts)
      parts.add = (material, ...rest) => {
        used.push(material)
        return add(material, ...rest)
      }
      addPipe(parts, straight, radius, 'red')
      return used
    }
    expect(insulationOf(0.0125)).toBeCloseTo(0.025)
    expect(drawn(0.0125)).toContain('cutInsulation')
    expect(drawn(0.006)).not.toContain('cutInsulation')
    expect(drawn(0.0125).filter((it) => it === 'galvanised').length).toBeGreaterThan(2)
  })
})

const hex = (colour: Color) => `#${colour.getHexString()}`

/** The colours at both ends of a stream when the core has calculated `flow`. */
function coloursOf(stream: Stream, flow: Flow): [string, string] {
  const [start, end] = [new Color(), new Color()]
  colourStream(stream, flow, new Map(), start, end)
  return [hex(start), hex(end)]
}

describe('the colour of a pipe', () => {
  it('follows the calculated temperatures from its start to its end', () => {
    for (const { id } of waterPipes) {
      const [stream, ...others] = built.streams.filter(({ flow }) => flow === id)
      if (!stream) throw new Error(`${id} has no stream`)
      expect(others).toEqual([])
      expect(stream.isFull).toBe(true)
      for (const [from, to] of [
        [85, 78],
        [55, 41],
        [30, 22],
      ] as const) {
        const colours = coloursOf(stream, { flow: 0.02, start: from, end: to })
        expect(colours, id).toEqual([cssColour('water', from), cssColour('water', to)])
      }
    }
  })

  it('changes through a radiator from the top to the bottom, and nowhere else', () => {
    const [start, end] = [cssColour('water', 55), cssColour('water', 42)]
    const streams = built.streams.filter(
      ({ flow, medium }) => flow === 'radiator-1/radiator/water' && medium === 'water',
    )
    const channels = streams.filter(
      ({ route: [from, to] }) => (from?.[1] ?? 0) > (to?.[1] ?? 0) + 0.3,
    )
    expect(channels.length).toBeGreaterThan(10)
    for (const stream of streams) {
      const heights = stream.route.map(([, y]) => y)
      const isHigh = Math.min(...heights) > 4.2
      const wanted = channels.includes(stream) ? [start, end] : isHigh ? [start, start] : [end, end]
      expect(coloursOf(stream, { flow: 0.02, start: 55, end: 42 })).toEqual(wanted)
    }
  })

  it('is that of both waters on both sides of the exchanger', () => {
    const flow = { flow: 0.1, start: 88, end: 47 }
    const streams = built.streams.filter((it) => it.flow === 'substation-1/heat-exchanger/primary')
    const [through, after] = streams
    if (!through || !after) throw new Error('The exchanger has no streams')
    expect(coloursOf(through, flow)).toEqual([cssColour('water', 88), cssColour('water', 47)])
    expect(coloursOf(after, flow)).toEqual([cssColour('water', 47), cssColour('water', 47)])
  })
})

describe('the heat below a ceiling panel', () => {
  const panel: Equipment = {
    id: 'ceiling-panel-1',
    name: 'Panel',
    type: 'ceiling-panel',
    room: 'meeting-room',
    position: { x_m: 17, y_m: 6, z_m: 6.65 },
    rotation_deg: 0,
    sizes: { length: { value: 4, unit: 'm' } },
  }
  const type = TYPES['ceiling-panel']
  if (!type) throw new Error('The ceiling panel is missing')
  const model = createEquipment(panel, type, materials)
  const ways = new Map(
    Object.entries(model.ways).map(([way, it]) => [`${panel.id}/${way}`, it] as const),
  )
  const streams = streamsOf(new Map(), ways, office.rooms)
  const falls = streams.filter(({ fallsIn }) => fallsIn !== undefined)

  it('falls from the plate towards the floor of its room, and rises nowhere', () => {
    expect(falls.length).toBe(3)
    expect(streams.some(({ risesIn }) => risesIn !== undefined)).toBe(false)
    for (const { route, fallsIn, flow } of falls) {
      expect([flow, fallsIn]).toEqual(['ceiling-panel-1/panel/water', 'meeting-room'])
      const heights = route.map(([, y]) => y)
      expect(heights).toEqual(heights.toSorted((a, b) => b - a))
      expect(heights[0]).toBeLessThan(6.65)
      expect(heights.at(-1)).toBeGreaterThan(3.6)
    }
  })

  it('leaves as warm as the water and arrives a little warmer than the room', () => {
    const [start, end] = [new Color(), new Color()]
    colourFalling({ flow: 0.02, start: 55, end: 45 }, 20, start, end)
    expect([hex(start), hex(end)]).toEqual([cssColour('water', 50), cssColour('air', 29)])
  })

  it('comes from water that passes the valve, and then all pipes on the plate', () => {
    const pipes = streams.filter(
      ({ flow, done }) =>
        flow === 'ceiling-panel-1/panel/water' && done?.[0] === 0 && done[1] === 1,
    )
    expect(pipes.length).toBe(4)
    expect(streams.some(({ flow }) => flow === 'ceiling-panel-1/valve/water')).toBe(true)
  })
})

describe('the warm air above a radiator', () => {
  const plumes = built.streams.filter(({ risesIn }) => risesIn !== undefined)

  it('rises in the room of each radiator, and stays under its ceiling', () => {
    const radiators = office.equipment.filter(({ type }) => type === 'radiator')
    for (const { id, room } of radiators) {
      const own = plumes.filter(({ flow }) => flow.startsWith(`${id}/`))
      expect(own.length, id).toBeGreaterThan(2)
      const { position, size } = office.rooms.find((it) => it.id === room) ?? {}
      const ceiling = (position?.z_m ?? 0) + (size?.height_m ?? 0)
      for (const { route, risesIn } of own) {
        expect(risesIn).toBe(room)
        expect(route.at(-1)?.[1]).toBeGreaterThan(route[0]?.[1] ?? Infinity)
        expect(route.at(-1)?.[1]).toBeLessThan(ceiling)
      }
    }
  })

  it('is faster above hotter water, and none when the radiator is as cold as the room', () => {
    const at = (start: number, end: number) => lookOfRising({ flow: 0, start, end }, 21)
    expect(at(21, 21)).toEqual({ speed: 0, strength: 0 })
    expect(at(15, 15)).toEqual({ speed: 0, strength: 0 })
    expect(at(35, 30).speed).toBeGreaterThan(0)
    expect(at(55, 45).speed).toBeGreaterThan(at(35, 30).speed)
    expect(at(55, 45).strength).toBeGreaterThan(at(35, 30).strength)
  })

  it('cools down to the temperature of the room', () => {
    const [start, end] = [new Color(), new Color()]
    colourRising({ flow: 0.02, start: 30, end: 26 }, 20, start, end)
    expect([hex(start), hex(end)]).toEqual([cssColour('air', 24), cssColour('air', 20)])
  })
})

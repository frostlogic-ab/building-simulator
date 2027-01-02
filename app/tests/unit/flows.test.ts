import {
  type BufferGeometry,
  Color,
  InstancedBufferGeometry,
  Mesh,
  MeshStandardNodeMaterial,
  Vector3,
} from 'three/webgpu'
import { float } from 'three/tsl'
import { describe, expect, it } from 'vitest'
import connectionsFile from '../../../buildings/one-room/connections.json'
import equipmentFile from '../../../buildings/one-room/equipment.json'
import roomsFile from '../../../buildings/one-room/rooms.json'
import { Installation } from '../../src/renderer/equipment/installation'
import { StreamDrawing } from '../../src/renderer/flows/drawing'
import {
  colourOf,
  cssColour,
  cssGradient,
  SCALES,
  type ScaleName,
} from '../../src/renderer/flows/scales'
import { colourStream, lookOf, type Stream, streamsOf } from '../../src/renderer/flows/streams'
import { lengthOf, spacedEvenly } from '../../src/renderer/scene/geometry'
import type { Materials } from '../../src/renderer/scene/materials'
import { Store } from '../../src/renderer/state/store'
import type { Connection, Equipment, Flow, Room, ServerMessage } from '../../src/shared/api'
// As text, because the part of the page that is tested here has no Node to read files with.
import recording from '../fixtures/one-room.jsonl?raw'
import { distance, EYES, seenBy } from './colour-blindness'

/** Stands in for the library, which needs a browser to load its images. */
const shared = new MeshStandardNodeMaterial()
const materials = new Proxy({} as Materials, { get: () => shared })

const model = {
  equipment: equipmentFile.equipment as unknown as Equipment[],
  connections: connectionsFile.connections as unknown as Connection[],
  rooms: roomsFile.rooms as unknown as Room[],
}

function streams(): Stream[] {
  const installation = new Installation(materials)
  installation.build(model)
  if (!installation.connections) throw new Error('Nothing was built')
  return streamsOf(installation.connections.ways, installation.waysThroughParts, model.rooms)
}

const ofFlow = (id: string) => streams().filter(({ flow }) => flow === id)

const duct = { medium: 'air', area: 0.05 } as const
const pipe = { medium: 'water', area: 0.0002 } as const

describe('the movement', () => {
  it('is none without a flow', () => {
    for (const stream of [duct, pipe]) {
      expect(lookOf(stream, 0)).toEqual({ speed: 0, strength: 0 })
    }
    // What leaks through a closed damper
    expect(lookOf(duct, 0.05)).toEqual({ speed: 0, strength: 0 })
  })

  it('is twice as fast, and stronger, with twice the flow', () => {
    for (const [stream, litres] of [
      [duct, 60],
      [pipe, 0.015],
    ] as const) {
      const [one, two] = [lookOf(stream, litres), lookOf(stream, 2 * litres)]
      expect(one.speed).toBeGreaterThan(0)
      expect(two.speed).toBeCloseTo(2 * one.speed)
      expect(two.strength).toBeGreaterThan(one.strength)
    }
  })

  it('is faster where the same flow has less room', () => {
    expect(lookOf({ ...duct, area: 0.025 }, 60).speed).toBeCloseTo(2 * lookOf(duct, 60).speed)
  })

  it('goes backwards when the flow does', () => {
    expect(lookOf(duct, -60)).toEqual({ ...lookOf(duct, 60), speed: -lookOf(duct, 60).speed })
  })
})

const hex = (colour: Color) => `#${colour.getHexString()}`

describe('the colour', () => {
  const flowsAt = (supply: Flow, room: number) =>
    new Map([
      ['supply', supply],
      ['extract', { flow: 1, start: room, end: room }],
    ])

  it('follows the temperature from blue to red', () => {
    const names = Object.keys(SCALES) as ScaleName[]
    for (const name of names) {
      const { stops } = SCALES[name]
      const [cold, warm] = [colourOf(name, -100), colourOf(name, 200)]
      expect(cold.b).toBeGreaterThan(2 * cold.r)
      expect(warm.r).toBeGreaterThan(2 * warm.b)
      // At and between the stops
      for (const [at, colour] of stops) expect(cssColour(name, at)).toBe(hex(colour))
      stops.slice(1).forEach(([to, colour], i) => {
        const [from, before] = stops[i] ?? [to, colour]
        const middle = before.clone().lerp(colour, 0.5)
        expect(cssColour(name, (from + to) / 2)).toBe(hex(middle))
      })
    }
  })

  it('is that of the medium at both ends of a stream', () => {
    const [start, end] = [new Color(), new Color()]
    const flow = { flow: 0.03, start: 60, end: 30 }
    colourStream({ medium: 'water' }, flow, new Map(), start, end)
    expect([hex(start), hex(end)]).toEqual([cssColour('water', 60), cssColour('water', 30)])
  })

  it('goes over to that of the room where air passes it', () => {
    const [start, end] = [new Color(), new Color()]
    const supply = { flow: 150, start: 12, end: 12 }
    const flows = flowsAt(supply, 22)
    colourStream({ medium: 'air', endsAs: 'extract' }, supply, flows, start, end)
    expect([hex(start), hex(end)]).toEqual([cssColour('air', 12), cssColour('air', 22)])
  })

  it('is the same in the legend, from its lowest to its highest value', () => {
    const gradient = cssGradient('water')
    expect(gradient).toContain(`90deg, ${cssColour('water', 20)}`)
    expect(gradient.endsWith(`${cssColour('water', 95)})`)).toBe(true)
  })
})

describe('colour blindness', () => {
  /** Temperatures that should look different, such as outdoor air, cooled air and supply air. */
  const STEPS: Record<ScaleName, number[]> = {
    air: [-10, 0, 8, 13, 17, 21, 25],
    water: [8, 20, 30, 40, 55, 70, 95],
    room: [0, 6, 12, 15, 18, 21, 24, 27],
  }
  /** About two and a half times what can just be seen side by side. */
  const CLEAR = 0.05

  it.each(Object.keys(EYES) as (keyof typeof EYES)[])(
    'leaves all temperatures of a scale apart for the %s',
    (eye) => {
      for (const [name, steps] of Object.entries(STEPS) as [ScaleName, number[]][]) {
        const seen = steps.map((celsius) => seenBy(eye, colourOf(name, celsius)))
        seen.forEach((a, i) => {
          seen.slice(i + 1).forEach((b, k) => {
            const apart = distance(a, b)
            const which = `${name}: ${String(steps[i])} and ${String(steps[i + k + 1])} °C`
            expect(apart, which).toBeGreaterThan(CLEAR)
          })
        })
      }
    },
  )
})

describe('the streams of a building', () => {
  it('follow each connection in the model from where it starts to where it ends', () => {
    const all = streams()
    for (const { id, medium, sizes } of model.connections) {
      const stream = all.find(({ flow, isFull }) => flow === id && isFull)
      if (!stream) throw new Error(`${id} has no stream`)
      expect(stream.medium).toBe(medium)
      // A cable is drawn as thick as it is easy to see.
      if (medium === 'electricity') continue
      expect(stream.radius * 2000).toBeCloseTo(Number(sizes?.['diameter']?.value), -1)
    }
    // Each one starts where the one before it ends.
    const endOf = (id: string) => ofFlow(id)[0]?.route.at(-1)
    const startOf = (id: string) => ofFlow(id)[0]?.route[0]
    for (const [before, after] of [
      ['outdoor-air-duct', 'ahu-1/outdoor-damper/air'],
      ['ahu-1/outdoor-damper/air', 'ahu-1/supply-filter/air'],
      ['ahu-1/supply-fan/air', 'ahu-1/coil/air'],
      ['ahu-1/coil/air', 'supply-air-duct'],
      ['extract-air-duct', 'ahu-1/extract-filter/air'],
      ['ahu-1/exhaust-damper/air', 'exhaust-air-duct'],
      ['heating-supply-pipe-1', 'shut-off-valve-1/valve/water'],
      ['shut-off-valve-1/valve/water', 'heating-supply-pipe-2'],
      ['heating-supply-pipe-2', 'ahu-1/heating-valve/water'],
      ['ahu-1/heating-valve/water', 'ahu-1/coil/water'],
      ['ahu-1/coil/water', 'heating-return-pipe'],
    ] as const) {
      const [end, start] = [endOf(before), startOf(after)]
      expect(
        end?.map((it) => expect.closeTo(it, 2) as number),
        `${before}, ${after}`,
      ).toEqual(start)
    }
  })

  it('go on from the supply duct through the room, and leave it as warm as the room', () => {
    const [room] = model.rooms
    if (!room) throw new Error('There is no room')
    const through = ofFlow('supply-air-duct').filter(({ isFull }) => !isFull)
    expect(through.length).toBeGreaterThan(1)
    for (const { endsAs, route, spreads } of through) {
      expect(endsAs).toBe('extract-air-duct')
      expect(spreads).toBe('outwards')
      for (const [x, y, z] of route) {
        expect(x).toBeGreaterThan(room.position.x_m)
        expect(x).toBeLessThan(room.position.x_m + room.size.width_m)
        expect(y).toBeGreaterThan(room.position.z_m)
        expect(y).toBeLessThan(room.position.z_m + room.size.height_m)
        expect(-z).toBeGreaterThan(room.position.y_m)
        expect(-z).toBeLessThan(room.position.y_m + room.size.depth_m)
      }
    }
  })

  it('all show a flow that the core has calculated', () => {
    const store = new Store()
    for (const line of recording.trimEnd().split('\n')) {
      const { at, received } = JSON.parse(line) as { at: number; received?: ServerMessage }
      if (received) store.receive(received, at)
    }
    const flows = store.building?.flows
    for (const { flow, medium, endsAs } of streams()) {
      // The recording is from before there was electricity.
      if (medium === 'electricity') continue
      expect(flows?.has(flow), flow).toBe(true)
      if (endsAs) expect(flows?.has(endsAs), endsAs).toBe(true)
    }
  })
})

describe('a line with evenly spaced points', () => {
  it('keeps its ends and its length', () => {
    const line = [
      [0, 0, 0],
      [3, 0, 0],
      [3, 1, 0],
    ] as const
    const spaced = spacedEvenly(line, 9)
    expect(spaced).toHaveLength(9)
    expect(spaced[0]).toEqual([0, 0, 0])
    expect(spaced.at(-1)).toEqual([3, 1, 0])
    expect(spaced[6]).toEqual([3, 0, 0])
    expect(lengthOf(spaced)).toBeCloseTo(4)
  })
})

describe('what is drawn of the streams', () => {
  const all = streams()
  const drawing = new StreamDrawing(float(1))
  drawing.build(all)
  const [skin, streaks] = drawing.object.children.map((it) => {
    if (!(it instanceof Mesh)) throw new Error('This is no mesh')
    return it.geometry as BufferGeometry
  })
  const look = { travel: 0, speed: 1, start: new Color(), end: new Color() }
  /** Shows the streams for so many frames, and tells which of them are drawn. */
  const drawn = (lookOfRow: (row: number) => { strength: number; level: number }, frames = 1) => {
    for (let i = 0; i < frames; i++) {
      all.forEach((_, row) => {
        drawing.show(row, { ...look, ...lookOfRow(row) })
      })
      drawing.update()
    }
    if (!skin || !(streaks instanceof InstancedBufferGeometry)) throw new Error('Nothing is drawn')
    const { index, attributes, drawRange } = skin
    const corners = [...(index?.array ?? [])].slice(0, drawRange.count)
    const rows = [...(streaks.attributes['stream']?.array ?? [])].slice(0, streaks.instanceCount)
    return {
      skins: [...new Set(corners.map((it) => attributes['stream']?.getX(it)))],
      streaks: [...new Set(rows)],
    }
  }
  const rowsOf = (isIt: (stream: Stream) => boolean) =>
    all.flatMap((stream, row) => (isIt(stream) ? [row] : []))
  const isPipe = ({ medium }: Stream) => medium === 'water'

  it('is nothing at first, and then everything that is in the picture, in the same order', () => {
    expect(drawn(() => ({ strength: 1, level: 0 }))).toEqual({ skins: [], streaks: [] })
    const some = drawn((row) => ({ strength: 1, level: row % 2 }))
    expect(some.skins).toEqual(rowsOf(({ isFull }) => isFull).filter((row) => row % 2 === 1))
    expect(some.streaks).toEqual(
      rowsOf(({ medium }) => medium !== 'electricity').filter((row) => row % 2 === 1),
    )
    expect(drawn(() => ({ strength: 1, level: 1 })).skins).toEqual(rowsOf(({ isFull }) => isFull))
  })

  it('is the water in the pipes also when it stands still, and nothing of still air', () => {
    const still = drawn(() => ({ strength: 0, level: 1 }), 40)
    expect(still.skins).toEqual(rowsOf((it) => isPipe(it) && it.isFull))
    expect(still.streaks).toEqual([])
  })

  it('has fewer corners and no streaks in the pipes from afar, and everything in a film', () => {
    const shown = () => ({ strength: 1, level: 1 })
    const corners = () => skin?.drawRange.count ?? 0
    /** Looks from so far above for long enough to notice it. */
    const from = (metres: number, pixels: number | null) => {
      for (let i = 0; i < 10; i++) drawing.seenFrom(new Vector3(0, metres, 0), pixels)
      return drawn(shown, 40)
    }
    const [close, closeCorners] = [from(0, 1e6), corners()]
    const far = from(200, 1000)
    expect(new Set(far.skins)).toEqual(new Set(close.skins))
    expect(corners()).toBeLessThan(0.7 * closeCorners)
    expect(far.streaks).toEqual(close.streaks.filter((row) => !isPipe(all[row] as Stream)))
    expect(from(200, null)).toEqual(close)
    expect(corners()).toBe(closeCorners)
  })
})

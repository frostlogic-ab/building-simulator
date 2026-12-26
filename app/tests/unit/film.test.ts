import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { captionNow, speedLabel } from '../../src/renderer/film/captions'
import { Player, type Screen } from '../../src/renderer/film/player'
import { LiveRun, ReplayRun, type Run } from '../../src/renderer/film/run'
import {
  actionOn,
  cameraPointOf,
  cameraViewOf,
  lengthOf,
  moved,
  pathOf,
  shotAround,
  shotsIn,
  showIn,
  withPoint,
  withUsableTimes,
} from '../../src/renderer/film/shots'
import { type View as CameraView, viewAlong, type Waypoint } from '../../src/renderer/scene/camera'
import type { Outcome } from '../../src/renderer/state/commands'
import type { Replay } from '../../src/renderer/state/replay'
import { Store } from '../../src/renderer/state/store'
import { systemsOf } from '../../src/renderer/ui/systems'
import { View } from '../../src/renderer/ui/view'
import type { ClientMessage, ClockMode, Film, ServerMessage, Shot } from '../../src/shared/api'
import equipmentFile from '../../../templates/office/equipment.json'
import filmFile from '../../../templates/office/film.json'
import recording from '../fixtures/one-room.jsonl?raw'

const VALVE = 'ahu-1/heating-valve'
const messages = recording
  .trimEnd()
  .split('\n')
  .map((line) => JSON.parse(line) as { at: number; received?: ServerMessage })
  .flatMap(({ at, received }) => (received ? [{ at, received }] : []))

/** A store that has heard the first messages of a real run, and what it sends to the core. */
function running(): { store: Store; sent: ClientMessage[]; hearRest: () => void } {
  const store = new Store()
  const sent: ClientMessage[] = []
  store.commands.connected((message) => {
    sent.push(message)
    store.receive({ type: 'accepted', id: message.id }, 0)
  })
  const [first, second, ...rest] = messages
  if (!first || !second) throw new Error('The recording is empty')
  store.receive(first.received, first.at)
  store.receive(second.received, second.at)
  return {
    store,
    sent,
    hearRest: () => {
      for (const { at, received } of rest) store.receive(received, at)
    },
  }
}

function buildingOf(store: Store) {
  if (!store.building) throw new Error('The store has no building')
  return store.building
}

const textOf = (text: string, store: Store) =>
  captionNow(text, buildingOf(store))
    .map((piece) => piece.text)
    .join('')

const camera = [
  cameraPointOf({ position: [0, 5, 40], target: [0, 3, 0] }, 2),
  cameraPointOf({ position: [10, 6, 38], target: [0, 3, 0] }, 0),
]
const shot = (name: string, more: Partial<Shot> = {}): Shot => ({ name, speed: 1, camera, ...more })

describe('captions', () => {
  it('follow the values of the simulation, and are not fixed numbers', () => {
    const { store, hearRest } = running()
    const template = `The valve is at {${VALVE}}, and the air at {ahu-1/supply-air:2}`
    const said = new Set<string>()
    const stop = store.subscribe(() => {
      const { points } = buildingOf(store)
      const valve = points.get(VALVE)?.true_value as number
      const air = points.get('ahu-1/supply-air')?.true_value as number
      const text = textOf(template, store)
      expect(text.replaceAll('−', '-')).toBe(
        `The valve is at ${valve.toFixed(0)} %, and the air at ${air.toFixed(2)} °C`,
      )
      said.add(text)
    })
    hearRest()
    stop()
    expect(said.size).toBeGreaterThan(10)
  })

  it('show what is true, and not what a sensor or a command says', () => {
    const { store } = running()
    const values = { commanded: 80, true_value: 31.4, measured: 30 }
    const building = { ...buildingOf(store), points: new Map([[VALVE, values]]) }
    expect(captionNow(`{${VALVE}:1}`, building)).toEqual([{ text: '31.4 %', isBold: false }])
  })

  it('have the time and the temperature of the rooms of the building', () => {
    const { store, hearRest } = running()
    const before = textOf('{time}, {rooms}', store)
    expect(before).toBe(`${buildingOf(store).time.slice(11, 16)}, 21.0 °C`)
    hearRest()
    expect(textOf('{time}', store)).toBe(buildingOf(store).time.slice(11, 16))
    expect(textOf('{rooms}', store)).toMatch(/^\d\d\.\d °C$/)
  })

  it('are bold between two pairs of asterisks, also around a value', () => {
    const { store } = running()
    const pieces = captionNow('{time}, **{outdoor/temperature:0}** outside', buildingOf(store))
    expect(pieces).toEqual([
      { text: `${buildingOf(store).time.slice(11, 16)}, `, isBold: false },
      { text: '−10 °C', isBold: true },
      { text: ' outside', isBold: false },
    ])
  })

  it('have a dash for a point that is not in the building', () => {
    const { store } = running()
    expect(textOf('{gone-1/heat} goes through', store)).toBe('– goes through')
    // Every object has these, and they are no values either.
    expect(textOf('{toString} {valueOf} {__proto__}', store)).toBe('– – –')
  })
})

describe('the label with the speed', () => {
  const at = (mode: ClockMode, trueSpeed: number | null, speed = 1) => {
    const building = { ...buildingOf(running().store), time: '2026-01-12T07:30:10' }
    return speedLabel({ ...building, mode, true_speed: trueSpeed }, speed)
  }

  it('always shows when time runs faster than in reality', () => {
    for (const speed of [2, 60, 600]) {
      // Also when a shot was made for another speed, and before the speed was measured.
      for (const measured of [speed, null]) {
        const label = { speed: `${String(speed)}×`, time: '07:30' }
        expect(at({ type: 'fast', speed }, measured)).toEqual(label)
      }
    }
  })

  it('has the true speed when the computer cannot keep up', () => {
    expect(at({ type: 'fast', speed: 600 }, 212.4)?.speed).toBe('212×')
  })

  it('stays while a time-lapse is paused, and is not there in real time', () => {
    expect(at({ type: 'paused' }, 0, 60)?.speed).toBe('60×')
    expect(at({ type: 'paused' }, 0)).toBeNull()
    expect(at({ type: 'live' }, 1)).toBeNull()
  })
})

describe('the way of the camera', () => {
  const place = (x: number, y = 0): CameraView => ({ position: [x, y, 0], target: [x, 0, -10] })
  const path: Waypoint[] = [
    { view: place(0), seconds: 2 },
    { view: place(4, 3), seconds: 1 },
    { view: place(10), seconds: 3 },
    { view: place(11), seconds: 1 },
  ]
  const xAt = (seconds: number) => viewAlong(path, seconds).position[0]
  const speedAt = (seconds: number) => (xAt(seconds + 0.0005) - xAt(seconds - 0.0005)) / 0.001

  it('passes each point at its time, and stays at the last one', () => {
    expect(viewAlong(path, 0)).toEqual(place(0))
    for (const [seconds, x, y] of [
      [2, 4, 3],
      [3, 10, 0],
      [6, 11, 0],
      [7, 11, 0],
      [99, 11, 0],
    ] as const) {
      const [atX, atY] = viewAlong(path, seconds).position
      expect(atX).toBeCloseTo(x)
      expect(atY).toBeCloseTo(y)
    }
    expect(viewAlong(path, -1)).toEqual(place(0))
  })

  it('starts and ends at rest, and never changes its speed all at once', () => {
    expect(speedAt(0.001)).toBeCloseTo(0, 1)
    expect(speedAt(5.999)).toBeCloseTo(0, 1)
    for (const seconds of [2, 3]) {
      expect(speedAt(seconds)).toBeGreaterThan(0.5)
      expect(speedAt(seconds - 0.0006)).toBeCloseTo(speedAt(seconds + 0.0006), 1)
    }
  })

  it('never goes further than the points around it', () => {
    for (let seconds = 0; seconds <= 6; seconds += 0.01) {
      expect(speedAt(seconds)).toBeGreaterThanOrEqual(-1e-6)
      expect(viewAlong(path, seconds).position[1]).toBeLessThanOrEqual(3 + 1e-9)
      expect(viewAlong(path, seconds).position[1]).toBeGreaterThanOrEqual(-1e-9)
    }
  })

  it('stands still with one point, and cuts between two at the same time', () => {
    expect(viewAlong([{ view: place(5), seconds: 4 }], 2)).toEqual(place(5))
    const cut = [
      { view: place(0), seconds: 1 },
      { view: place(1), seconds: 0 },
      { view: place(7), seconds: 1 },
      { view: place(8), seconds: 0 },
    ]
    expect(viewAlong(cut, 0.999).position[0]).toBeCloseTo(1, 1)
    expect(viewAlong(cut, 1).position[0]).toBe(7)
  })
})

describe('the player', () => {
  let log: string[]
  let views: CameraView[]
  let failed: string[]
  let answer: Outcome

  const run: Run = {
    enter: () => Promise.resolve({ accepted: true }),
    back: () => {
      log.push('back')
      return Promise.resolve(answer)
    },
    go: (speed) => {
      log.push(`go ${String(speed)}`)
      return Promise.resolve({ accepted: true })
    },
    act: (action) => {
      log.push(`${action.type} ${action.point}`)
      return Promise.resolve(answer)
    },
    leave: () => Promise.resolve({ accepted: true }),
  }
  const screen: Screen = {
    cover: (isCovered) => {
      log.push(isCovered ? 'dark' : 'light')
      return Promise.resolve()
    },
    show: (view) => log.push(`show ${view?.system ?? 'all'}`),
    look: (view) => views.push(view),
    changed: () => undefined,
    failed: (reason) => failed.push(reason),
  }

  beforeEach(() => {
    log = []
    views = []
    failed = []
    answer = { accepted: true }
  })

  const settled = () => new Promise((resolve) => setTimeout(resolve))

  it('puts the building back before each shot, and begins again after the last one', async () => {
    const player = new Player(
      [shot('One', { view: { system: 'air' }, speed: 60 }), shot('Two')],
      run,
      screen,
    )
    await player.begin(0)
    expect(log).toEqual(['dark', 'back', 'show air', 'go 60', 'light'])
    expect(views).toEqual([cameraViewOf(camera[0] ?? never())])
    player.tick(1)
    expect(views.at(-1)?.position[0]).toBeCloseTo(5)
    expect(player.index).toBe(0)

    log = []
    player.tick(1)
    await settled()
    expect(player.index).toBe(1)
    expect(log).toEqual(['dark', 'back', 'show all', 'go 1', 'light'])
    player.tick(2)
    await settled()
    expect(player.index).toBe(0)
  })

  it('has the shot from before in the picture until that is dark', async () => {
    const shown: string[] = []
    const seen = () => shown.push(`${log.at(-1) ?? ''}: ${player.shown?.name ?? '-'}`)
    const player: Player = new Player([shot('One'), shot('Two')], run, {
      ...screen,
      changed: () => void seen(),
    })
    await player.begin(0)
    log = ['One plays']
    shown.length = 0
    await player.begin(1)
    expect(player.index).toBe(1)
    expect(shown).toEqual(['One plays: One', 'show all: Two', 'go 1: Two'])
    // A change of the shot in the editor is seen at once.
    player.setShots([shot('One'), shot('New name')])
    expect(player.shown?.name).toBe('New name')
  })

  it('stays at its shot when that gets another place in the list', async () => {
    const [one, two, three] = [shot('One'), shot('Two'), shot('Three')]
    const player = new Player([one, two, three], run, screen)
    await player.begin(2, { still: true })
    player.setShots([one, three, two], 1)
    expect([player.index, player.shot?.name, player.shown?.name]).toEqual([1, 'Three', 'Three'])
  })

  it('lets each event happen once, at its time', async () => {
    const events: Shot['events'] = [
      { at_s: 1.5, action: { type: 'change-physically', point: 'valve-1/open', value: false } },
      { at_s: 0.5, action: { type: 'show', view: { system: 'temp' } } },
    ]
    const player = new Player([shot('One', { events })], run, screen)
    await player.begin(0)
    log = []
    player.tick(0.4)
    expect(log).toEqual([])
    player.tick(0.2)
    expect(log).toEqual(['show temp'])
    player.tick(1)
    player.tick(0.1)
    expect(log).toEqual(['show temp', 'change-physically valve-1/open'])
  })

  it('says what could not be done, and goes on', async () => {
    const events: Shot['events'] = [{ at_s: 0, action: { type: 'set-auto', point: 'gone-1/fan' } }]
    const player = new Player([shot('One', { events })], run, screen)
    await player.begin(0)
    answer = { accepted: false, reason: 'there is no such point' }
    player.tick(0.1)
    await settled()
    expect(failed).toEqual(['there is no such point'])
    player.tick(0.5)
    expect(player.seconds).toBeCloseTo(0.6)
  })

  it('stands still with the building while it is paused', async () => {
    const player = new Player([shot('One', { speed: 600 })], run, screen)
    await player.begin(0)
    log = []
    await player.setPlaying(false)
    player.tick(1)
    expect(player.seconds).toBe(0)
    await player.setPlaying(true)
    player.tick(1)
    expect(player.seconds).toBe(1)
    expect(log).toEqual(['go 0', 'go 600'])
  })

  it('forgets a shot that is not there yet when another one is chosen', async () => {
    const player = new Player([shot('One'), shot('Two'), shot('Three')], run, screen)
    await Promise.all([player.begin(1), player.begin(-1)])
    expect(player.shot?.name).toBe('Three')
    expect(log.filter((it) => it === 'back')).toHaveLength(1)
    player.stop()
    views = []
    player.tick(1)
    expect(views).toEqual([])
  })

  it('plays one shot alone for a preview, and waits at the beginning of a still one', async () => {
    const player = new Player([shot('One'), shot('Two')], run, screen)
    const ended = vi.fn()
    await player.begin(0, { ended })
    player.tick(2)
    expect(ended).toHaveBeenCalledOnce()
    expect(player.index).toBe(0)

    log = []
    await player.begin(1, { still: true })
    expect(log).toEqual(['dark', 'back', 'show all', 'light'])
    player.tick(1)
    expect(player.seconds).toBe(0)
  })
})

const never = (): never => {
  throw new Error('It is not there')
}

describe('a building that runs', () => {
  it('is kept on the way in, goes back before each shot, and is left as it was', async () => {
    const { store, sent } = running()
    const { mode } = buildingOf(store)
    const run = new LiveRun(store)
    expect(await run.enter()).toEqual({ accepted: true })
    await run.back()
    await run.go(60)
    await run.act({ type: 'set-hand', point: VALVE, value: 0 })
    await run.leave()
    expect(sent.map(({ command }) => command)).toEqual([
      { type: 'set-mode', mode: { type: 'paused' } },
      { type: 'keep-moment' },
      { type: 'set-mode', mode: { type: 'paused' } },
      { type: 'return-to-moment', keep: true },
      { type: 'set-mode', mode: { type: 'fast', speed: 60 } },
      { type: 'set-hand', point: VALVE, value: 0 },
      { type: 'set-mode', mode: { type: 'paused' } },
      { type: 'return-to-moment', keep: false },
      { type: 'set-mode', mode },
    ])
  })

  it('goes on as before when it cannot be kept', async () => {
    const { store } = running()
    const { mode } = buildingOf(store)
    const sent: ClientMessage['command'][] = []
    store.commands.connected(({ id, command }) => {
      sent.push(command)
      const isKept = command.type !== 'keep-moment'
      const reason = 'the run is being recorded'
      store.receive(isKept ? { type: 'accepted', id } : { type: 'refused', id, reason }, 0)
    })
    const outcome = await new LiveRun(store).enter()
    expect(outcome).toEqual({ accepted: false, reason: 'the run is being recorded' })
    expect(sent.at(-1)).toEqual({ type: 'set-mode', mode })
  })

  it('shows at once what it was, with its past, when it has gone back', () => {
    const { store, hearRest } = running()
    const first = buildingOf(store)
    hearRest()
    expect(buildingOf(store).activity).not.toEqual([])
    const state = messages[1]?.received
    if (state?.type !== 'state') throw new Error('The second message is the first state')
    store.receive({ ...state, went_back: true }, 1e6)
    const back = buildingOf(store)
    expect(back.time).toBe(first.time)
    expect(back.points).toEqual(first.points)
    expect(back.priorities).toEqual(first.priorities)
    expect(back.activity).toEqual(first.activity)
    // The 3D view does not have to be built again.
    expect(back.model.rooms).toBe(first.model.rooms)
    expect(store.smoothed(VALVE, 1e6)).toBe(first.points.get(VALVE)?.true_value)
  })
})

describe('a recording', () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  it('begins each shot at the same time, and leaves out what would change it', async () => {
    const { store, sent } = running()
    const log: string[] = []
    const replay = {
      seconds: 120,
      setMode: (mode: ClockMode) => log.push(mode.type === 'fast' ? '60x' : mode.type),
      jump: (to: number) => {
        log.push(`to ${String(to)}`)
        return Promise.resolve()
      },
    }
    const run = new ReplayRun(store, replay as unknown as Replay)
    await run.enter()
    replay.seconds = 900
    await run.back()
    await run.go(60)
    expect(await run.act()).toEqual({ accepted: true })
    await run.leave()
    expect(log.slice(0, -1)).toEqual(['paused', 'paused', 'to 120', '60x', 'paused', 'to 120'])
    expect(log.at(-1)).toBe(buildingOf(store).mode.type)
    expect(sent).toEqual([])
  })

  it('is filmed from its beginning when it has ended, and is at its end again after it', async () => {
    const { store } = running()
    const jumps: number[] = []
    const replay = {
      seconds: 900,
      recording: { first: 100, last: 900 },
      setMode: () => undefined,
      jump: (to: number) => {
        jumps.push(to)
        return Promise.resolve()
      },
    }
    const run = new ReplayRun(store, replay as unknown as Replay)
    await run.enter()
    await run.back()
    expect(jumps).toEqual([100])
    expect(run.left).toBe(800)
    await run.leave()
    expect(jumps).toEqual([100, 900])
  })

  it('can get other shots, although nothing in it can be changed', async () => {
    const { store, sent } = running()
    store.startReplay(new Set())
    const film: Film = { shots: [shot('One')] }
    expect(await store.commands.send({ type: 'set-film', film })).toEqual({ accepted: true })
    expect((await store.commands.send({ type: 'undo' })).accepted).toBe(false)
    expect(sent).toHaveLength(1)
  })
})

describe('shots', () => {
  const view: CameraView = { position: [1.234, 5.678, 9], target: [0, 2, -3] }

  it('have their places in the directions of the building file', () => {
    const point = cameraPointOf(view, 4)
    expect(point).toEqual({
      position: { x_m: 1.23, y_m: -9, z_m: 5.68 },
      target: { x_m: 0, y_m: 3, z_m: 2 },
      duration_s: 4,
    })
    expect(cameraViewOf(point)).toEqual({ position: [1.23, 5.68, 9], target: [0, 2, -3] })
  })

  it('get a new camera point at the end, to which the camera then moves', () => {
    const one = withPoint([], view)
    expect(one.map((it) => it.duration_s)).toEqual([4])
    const two = withPoint(one, view)
    expect(two.map((it) => it.duration_s)).toEqual([4, 0])
    expect(withPoint(two, view).map((it) => it.duration_s)).toEqual([4, 4, 0])
    expect(lengthOf({ camera: withPoint(two, view) })).toBe(8)
  })

  it('always have a length that the building file allows', () => {
    const points = (...times: number[]) => times.map((seconds) => cameraPointOf(view, seconds))
    const timesOf = (...times: number[]) =>
      withUsableTimes(points(...times)).map((it) => it.duration_s)
    // The first of two points was removed, and the one that is left took no time.
    expect(timesOf(0)).toEqual([4])
    expect(timesOf(0, 0)).toEqual([0, 4])
    expect(timesOf(0.5, 0)).toEqual([0.5, 0])
    expect(timesOf(100, 550, 0)).toEqual([100, 500, 0])
    expect(lengthOf({ camera: withUsableTimes(points(600, 600, 600)) })).toBe(600)
  })

  it('change places, and stay at the ends of the list', () => {
    expect(moved(['a', 'b', 'c'], 0, 1)).toEqual(['b', 'a', 'c'])
    expect(moved(['a', 'b', 'c'], 2, -1)).toEqual(['a', 'c', 'b'])
    expect(moved(['a', 'b', 'c'], 2, 1)).toEqual(['a', 'b', 'c'])
    expect(moved(['a', 'b', 'c'], 0, -1)).toEqual(['a', 'b', 'c'])
  })

  it('are those that the building has now, also over a recording of it', () => {
    const { live } = running().store
    if (!live) throw new Error('The store has no building')
    const withShots = (name: string, shots: Shot[]) => ({
      ...live,
      model: { ...live.model, name, film: { shots } },
    })
    const now = withShots('Office', [shot('New')])
    const old = withShots('Office', [shot('Old')])
    const other = withShots('Store', [shot('Other')])
    expect(shotsIn({ live: now, building: old })).toEqual({ film: now.model.film, canChange: true })
    const ofOther = { film: other.model.film, canChange: false }
    expect(shotsIn({ live: now, building: other })).toEqual(ofOther)
    expect(shotsIn({ live, building: live })).toEqual({ film: { shots: [] }, canChange: true })
  })

  it('go round a building that has none of its own', () => {
    const around = shotAround([view, view, view])
    expect(pathOf(around).map(({ seconds }) => seconds)).toEqual([8, 8, 0])
    expect(around.caption).toBeUndefined()
  })

  it('show only what is in the building', () => {
    const building = buildingOf(running().store)
    const shown = new View()
    showIn(shown, { system: 'air', inside: 'ahu-1', top_floor: 0, front_closed: true }, building)
    expect(shown.selected).toEqual({ kind: 'equipment', id: 'ahu-1' })
    expect([shown.system, shown.topFloor, shown.isFrontClosed]).toEqual(['air', 0, true])
    showIn(shown, { system: 'steam', inside: 'gone-1' }, building)
    expect([shown.system, shown.selected, shown.topFloor]).toEqual(['all', null, null])
    expect(shown.isFrontClosed).toBe(false)
  })

  it('change a point as a person can', () => {
    const { points } = buildingOf(running().store).model
    const typeOf = (id: string) => {
      const info = points.find((point) => point.id === id)
      return info && actionOn(info, 1)?.type
    }
    expect(typeOf('shut-off-valve-1/open')).toBe('change-physically')
    expect(typeOf(VALVE)).toBe('set-hand')
    expect(typeOf('ahu-1/supply-air-setpoint')).toBe('write')
    expect(typeOf('ahu-1/supply-air')).toBeUndefined()
  })
})

describe('the shots of the office', () => {
  const { shots } = filmFile as Film
  const { equipment } = equipmentFile
  const types = import.meta.glob<string>('../../../equipment/*/equipment.json', {
    eager: true,
    query: '?raw',
    import: 'default',
  })
  /** The file of a type. The ids of its points are among the other ids there. */
  const fileOf = (type: string) => types[`../../../equipment/${type}/equipment.json`]

  it('are there for the building, the air and the heat', () => {
    const systems = shots.map(({ view }) => view?.system ?? 'all')
    expect(systems).toEqual(expect.arrayContaining(['air', 'heat', 'temp']))
    for (const it of shots) expect(lengthOf(it)).toBeGreaterThan(5)
    const known = systemsOf(buildingOf(running().store)).map(({ id }) => id)
    expect(known).toEqual(expect.arrayContaining(systems))
  })

  it('name only what the office has', () => {
    const texts = shots.flatMap(({ caption }) => [caption?.title ?? '', caption?.text ?? ''])
    const inTexts = texts.flatMap((text) =>
      [...text.matchAll(/\{([^{}:]+)/g)].map(([, name]) => name ?? ''),
    )
    const actions = shots.flatMap(({ events = [] }) => events.map(({ action }) => action))
    const inEvents = actions.flatMap((action) => (action.type === 'show' ? [] : [action.point]))
    const points = [...inTexts, ...inEvents].filter((it) => it.includes('/'))
    expect(points.length).toBeGreaterThan(4)
    for (const id of points) {
      const [owner = '', name = ''] = id.split('/')
      if (owner === 'outdoor') continue
      const type = equipment.find((it) => it.id === owner)?.type ?? ''
      expect(fileOf(type), id).toContain(`"id": "${name}"`)
    }
    expect(inTexts.filter((it) => !it.includes('/')).every((it) => it === 'time')).toBe(true)
  })
})

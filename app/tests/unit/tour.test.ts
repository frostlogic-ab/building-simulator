import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import type { Equipment, Tour, Tours } from '../../src/shared/api'
import { TYPES } from '../../src/renderer/equipment/type'
import { firstMoment, type StateMessage } from '../../src/renderer/state/building'
import { type Stop, textNow, TourPlayer } from '../../src/renderer/ui/tour'
import { View } from '../../src/renderer/ui/view'
import { readRecording } from '../fixtures/recording'

const ROOT = join(import.meta.dirname, '../../..')
const json = (...path: string[]) => JSON.parse(readFileSync(join(ROOT, ...path), 'utf8')) as unknown

/** What the test reads of an equipment.json. The rest of it is not for the app. */
interface Described {
  points: Record<string, unknown>[]
  sensors: { id: string }[]
  actuators: { id: string }[]
  body: { id: string }[]
  tour?: (Stop & { parts: string[] })[]
}
const described = (type: string) => json('equipment', type, 'equipment.json') as Described

const FOLDERS = readdirSync(join(ROOT, 'equipment')).filter((it) =>
  existsSync(join(ROOT, 'equipment', it, 'equipment.json')),
)
const WITH_TOUR = FOLDERS.filter((it) => described(it).tour)

/** The points that a type has on the network, by id. */
const pointsOf = (type: string): string[] =>
  described(type).points.map((point) => {
    const [first] = Object.values(point)
    return typeof point['id'] === 'string' ? point['id'] : (first as { id: string }).id
  })

const TEMPLATES = readdirSync(join(ROOT, 'templates')).filter((it) =>
  existsSync(join(ROOT, 'templates', it, 'tours.json')),
)
const toursOf = (template: string) => json('templates', template, 'tours.json') as Tours

/** Every point of a template. Those of the weather and of the people do not belong to equipment. */
function pointsIn(template: string): Set<string> {
  const { equipment } = json('templates', template, 'equipment.json') as { equipment: Equipment[] }
  return new Set([
    'outdoor/temperature',
    ...equipment.flatMap(({ id, type }) => {
      const { sensors, actuators } = described(type)
      const parts = [...sensors, ...actuators].map((it) => it.id)
      return [...pointsOf(type), ...parts].map((point) => `${id}/${point}`)
    }),
  ])
}

/** What stands in braces in a text, without the number of decimals. */
const namesIn = (text: string): string[] =>
  [...text.matchAll(/\{([^{}:]+)(?::\d)?\}/g)].map(([, name = '']) => name)
const withoutNames = (text: string) => text.replace(/\{[^{}]+\}/g, '')

/** So that nobody mistakes a number that was written down for a live one. */
function expectOnlyLiveNumbers({ title, text }: Stop): void {
  expect(namesIn(title), title).toEqual([])
  for (const written of [title, withoutNames(text)]) expect(written).not.toMatch(/[\d{}]/)
}

describe('the tours of the equipment', () => {
  it('are there for each larger unit', () => {
    for (const type of [
      'ahu',
      'district-heating-substation',
      'hot-water-station',
      'chiller',
      'refrigeration-plant',
      'co2-plant',
      'gas-cooler',
      'main-switchboard',
    ]) {
      expect(WITH_TOUR, type).toContain(type)
      // The app has them too, and not only the folder.
      expect(TYPES[type]?.tour?.length, type).toBeGreaterThan(1)
    }
  })

  it.each(WITH_TOUR)('%s: every number comes from a point that it has', (type) => {
    const points = pointsOf(type)
    const parts = described(type).body.map(({ id }) => id)
    const stops = described(type).tour ?? []
    for (const stop of stops) {
      expectOnlyLiveNumbers(stop)
      for (const name of namesIn(stop.text)) expect(points, stop.title).toContain(name)
      for (const part of stop.parts) expect(parts, stop.title).toContain(part)
    }
    expect(stops.flatMap(({ text }) => namesIn(text))).not.toEqual([])
  })
})

describe('the tours of the templates', () => {
  it('are there for the office: one of the building, and one of the BMS', () => {
    expect(toursOf('office').building?.stops.length).toBeGreaterThan(3)
    expect(toursOf('office').bms?.stops.length).toBeGreaterThan(3)
  })

  it.each(TEMPLATES)('%s: every number comes from a point that it has', (template) => {
    const points = pointsIn(template)
    const { building, bms } = toursOf(template)
    const tours = [building, bms].filter((it): it is Tour => it !== undefined)
    for (const stop of tours.flatMap(({ stops }) => stops)) {
      expectOnlyLiveNumbers(stop)
      for (const name of namesIn(stop.text)) {
        if (name !== 'time' && name !== 'rooms') expect(points, stop.title).toContain(name)
      }
      for (const { at_s: at, action } of stop.events ?? []) {
        // Before the tour goes on.
        expect(at, stop.title).toBeLessThan(stop.duration_s)
        if (action.type !== 'show') expect(points, stop.title).toContain(action.point)
      }
    }
  })
})

describe('the text of a stop', () => {
  const messages = readRecording().flatMap(({ received }) => (received ? [received] : []))
  const model = messages.find((it) => it.type === 'model')
  const state = messages.find((it): it is StateMessage => it.type === 'state')
  if (!model || !state) throw new Error('The recording has no building')
  const building = firstMoment(model, {
    ...state,
    points: { ...state.points, 'ahu-1/supply-air': { true_value: 19.04, measured: 25 } },
  })

  it('has the true values of the equipment that the tour is of', () => {
    expect(textNow('It is {supply-air} now.', building, 'ahu-1')).toBe('It is 19.0 °C now.')
    expect(textNow('It is {supply-air:0}.', building, 'ahu-1')).toBe('It is 19 °C.')
  })

  it('has those of any equipment in a tour of the building', () => {
    expect(textNow('{ahu-1/supply-air:0} at {time}', building)).toBe(
      `19 °C at ${state.time.slice(11, 16)}`,
    )
  })

  it('has a dash for what is gone', () => {
    expect(textNow('It is {gone/temperature}.', building)).toBe('It is –.')
  })
})

describe('the player', () => {
  const STOPS = [1, 2, 3].map((it) => ({ title: `Stop ${String(it)}`, text: '', duration_s: it }))
  const create = () => {
    const screen = { arrive: vi.fn(), changed: vi.fn(), ended: vi.fn() }
    return { screen, player: new TourPlayer(STOPS, screen) }
  }

  it('goes from stop to stop by itself, and ends after the last one', () => {
    const { player, screen } = create()
    player.tick(100)
    expect(player.index).toBeNull()
    player.play()
    expect(player.index).toBe(0)
    player.tick(0.9)
    expect(player.index).toBe(0)
    player.tick(0.1)
    expect(player.index).toBe(1)
    player.tick(2)
    player.tick(3)
    expect(player.index).toBeNull()
    expect(player.isPlaying).toBe(false)
    expect(screen.arrive.mock.calls).toEqual([[0], [1], [2]])
    expect(screen.ended).toHaveBeenCalledOnce()
  })

  it('waits while it is paused, and then stays for the rest of the time', () => {
    const { player, screen } = create()
    player.play()
    player.tick(1)
    player.tick(1.5)
    player.pause()
    player.tick(100)
    expect(player.index).toBe(1)
    player.play()
    // It does not come to the same stop again.
    expect(screen.arrive).toHaveBeenCalledTimes(2)
    expect(screen.changed.mock.calls).toEqual([[true], [false], [true]])
    player.tick(0.5)
    expect(player.index).toBe(2)
  })

  it('goes back and on by hand, and goes on playing only if it did', () => {
    const { player, screen } = create()
    player.back()
    expect(player.index).toBeNull()
    player.go(1)
    player.tick(100)
    expect(player.index).toBe(1)
    player.back()
    player.back()
    expect(player.index).toBe(0)
    expect(player.seconds).toBe(0)
    player.play()
    player.next()
    expect(player.isPlaying).toBe(true)
    player.next()
    player.next()
    expect(player.index).toBeNull()
    player.end()
    expect(screen.ended).toHaveBeenCalledOnce()
  })
})

describe('the view', () => {
  it('is at a stop only while the same equipment is selected', () => {
    const view = new View()
    view.selected = { kind: 'equipment', id: 'chiller-1' }
    view.tourStop = 2
    expect(view.tourStop).toBe(2)
    view.selected = { kind: 'equipment', id: 'ahu-1' }
    expect(view.tourStop).toBeNull()
  })

  it('goes back to what the user was looking at', () => {
    const view = new View()
    view.system = 'heat'
    view.selected = { kind: 'room', id: 'office-1' }
    view.topFloor = 1
    const putBack = view.remember()
    view.system = 'temp'
    view.topFloor = null
    view.screen = 'bms'
    putBack()
    expect(view).toMatchObject({ system: 'heat', topFloor: 1, screen: 'building' })
    expect(view.selected).toEqual({ kind: 'room', id: 'office-1' })
  })
})

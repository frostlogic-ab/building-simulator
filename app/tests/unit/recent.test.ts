import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, expect, it } from 'vitest'
import { Recent } from '../../src/main/recent'

let folder: string
let recent: Recent
beforeEach(() => {
  folder = mkdtempSync(join(tmpdir(), 'recent-'))
  recent = new Recent(join(folder, 'user'))
})
afterEach(() => {
  rmSync(folder, { recursive: true, force: true })
})

function building(name: string, more: object = {}): string {
  const path = join(folder, name)
  mkdirSync(path)
  writeFileSync(join(path, 'building.json'), JSON.stringify({ name, ...more }))
  return path
}

it('has the last building first, with what its files say now', () => {
  const a = building('A', { location: { source: 'Kiruna' }, template: { id: 'house', version: 1 } })
  const b = building('B')
  recent.opened(a, new Date('2026-12-24T10:00:00Z'))
  recent.opened(b)
  recent.opened(a, new Date('2026-12-24T12:00:00Z'))
  expect(recent.all().map((it) => it.name)).toEqual(['A', 'B'])
  expect(recent.all()[0]).toEqual({
    folder: a,
    folderName: 'A',
    name: 'A',
    place: 'Kiruna',
    template: 'house',
    openedAt: '2026-12-24T12:00:00.000Z',
    leftAt: null,
  })
  expect(recent.has(a)).toBe(true)
  expect(recent.has(folder)).toBe(false)

  rmSync(b, { recursive: true })
  expect(recent.all().map((it) => it.name)).toEqual(['A'])
})

it('keeps the state of each building until that is not recent any more', () => {
  const first = building('First')
  recent.opened(first)
  expect(recent.stateOf(first)).toBeUndefined()
  writeFileSync(recent.newState(first), '{}')
  recent.left(first, '2026-01-12T14:30:00')
  recent.opened(first)
  const state = recent.stateOf(first)
  expect(state).toBeDefined()
  expect(recent.all()[0]?.leftAt).toBe('2026-01-12T14:30:00')
  // The next start of the app finds the same.
  expect(new Recent(join(folder, 'user')).stateOf(first)).toBe(state)

  for (let i = 0; i < 12; i += 1) recent.opened(building(`Other ${String(i)}`))
  expect(recent.all()).toHaveLength(12)
  expect(recent.has(first)).toBe(false)
  expect(existsSync(state ?? '')).toBe(false)
})

it('begins anew when its file is damaged', () => {
  const a = building('A')
  mkdirSync(join(folder, 'user'))
  writeFileSync(join(folder, 'user/recent.json'), '[{"folder": 1}, null')
  expect(recent.all()).toEqual([])
  recent.opened(a)
  expect(recent.all()).toHaveLength(1)
})

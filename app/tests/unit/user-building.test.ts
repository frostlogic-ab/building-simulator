import {
  cpSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { afterEach, beforeEach, expect, it } from 'vitest'
import { keepOwnCopy } from '../../src/main/user-building'

let folder: string
const at = (...path: string[]) => join(folder, ...path)

beforeEach(() => {
  folder = mkdtempSync(join(tmpdir(), 'user-building-'))
  write('packed/rooms.json', 'rooms 1')
  write('packed/bms/control.json', 'control 1')
})
afterEach(() => {
  rmSync(folder, { recursive: true })
})

function write(file: string, text: string): void {
  mkdirSync(dirname(at(file)), { recursive: true })
  writeFileSync(at(file), text)
}

const start = () => {
  keepOwnCopy(at('packed'), at('own'), at('original'))
}
const read = (file: string) => readFileSync(at(file), 'utf8')

it('copies the packed building once, and leaves the packed one alone', () => {
  start()
  expect(read('own/bms/control.json')).toBe('control 1')
  write('own/rooms.json', 'mine')
  start()
  expect(read('own/rooms.json')).toBe('mine')
  expect(read('packed/rooms.json')).toBe('rooms 1')
})

it('follows an update of the app when the user has changed nothing', () => {
  start()
  write('own/bms/trends.sqlite', 'stored by the BMS')
  write('packed/rooms.json', 'rooms 2')
  write('packed/weather.json', 'new')
  rmSync(at('packed/bms/control.json'))
  start()
  expect(read('own/rooms.json')).toBe('rooms 2')
  expect(read('own/weather.json')).toBe('new')
  expect(readdirSync(at('own/bms'))).toEqual(['trends.sqlite'])

  write('packed/rooms.json', 'rooms 3')
  start()
  expect(read('own/rooms.json')).toBe('rooms 3')
})

it('keeps the whole building of a user who has changed one file', () => {
  start()
  write('own/bms/control.json', 'mine')
  write('packed/rooms.json', 'rooms 2')
  write('packed/bms/control.json', 'control 2')
  start()
  expect(read('own/bms/control.json')).toBe('mine')
  expect(read('own/rooms.json')).toBe('rooms 1')
})

it('keeps a file of the user that a new version also brings', () => {
  start()
  write('own/weather.json', 'mine')
  write('packed/weather.json', 'new')
  start()
  expect(read('own/weather.json')).toBe('mine')
})

it('finishes a copy that was interrupted, without replacing what is there', () => {
  write('own/rooms.json', 'mine')
  start()
  expect(read('own/rooms.json')).toBe('mine')
  expect(read('own/bms/control.json')).toBe('control 1')
})

it('finishes an update that was interrupted', () => {
  start()
  write('packed/rooms.json', 'rooms 2')
  write('packed/bms/control.json', 'control 2')
  cpSync(at('packed/rooms.json'), at('own/rooms.json'))
  start()
  expect(read('own/bms/control.json')).toBe('control 2')
})

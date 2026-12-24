import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { BmsProject } from '../../src/main/bms-process'

const original = join(import.meta.dirname, '../../../buildings/one-room/bms')

let folder: string
let project: BmsProject
beforeEach(() => {
  folder = join(mkdtempSync(join(tmpdir(), 'bsim-project-')), 'bms')
  cpSync(original, folder, { recursive: true, filter: (path) => !path.includes('trends.sqlite') })
  project = new BmsProject(folder)
})
afterEach(() => {
  project.removeCopy()
  rmSync(join(folder, '..'), { recursive: true, force: true })
})

const heater = (changes: object = {}) =>
  `${JSON.stringify({ device: 'heater-1', host: '127.0.0.1', port: 5023, points: [], ...changes }, null, 2)}\n`

describe('The project of the BMS', () => {
  it('gets a device with the address list that the core gave, and lets go of it', () => {
    project.add(heater())
    expect(project.devices()).toEqual(['ahu-1', 'heater-1', 'room-unit-1'])
    expect(readFileSync(join(folder, 'devices/heater-1.json'), 'utf8')).toBe(heater())
    project.add(heater({ port: 5024 }))
    expect(project.devices()).toHaveLength(3)

    project.remove('heater-1')
    expect(project.devices()).toEqual(['ahu-1', 'room-unit-1'])
    // Nothing is left to do.
    project.remove('heater-1')
  })

  it('writes nothing but address lists of devices of this computer', () => {
    for (const text of [
      'no JSON',
      'null',
      heater({ device: '../control' }),
      heater({ device: 'a/b' }),
      heater({ device: '' }),
      heater({ host: '10.0.0.1' }),
      heater({ port: undefined }),
    ]) {
      expect(() => {
        project.add(text)
      }).toThrow()
    }
    expect(project.devices()).toEqual(['ahu-1', 'room-unit-1'])
  })

  it('keeps a device that the BMS needs', () => {
    expect(() => {
      project.remove('room-unit-1')
    }).toThrow('control.json of the BMS project uses a point of room-unit-1.')
    expect(project.devices()).toContain('room-unit-1')
  })

  it('has the same devices in the copy for other ports', async () => {
    const addresses = new Map([
      ['ahu-1', '127.0.0.1:6001'],
      ['heater-1', '127.0.0.1:6003'],
    ])
    project.add(heater())
    const copy = await project.at(addresses)
    expect(copy).not.toBe(folder)
    expect(readFileSync(join(copy, 'devices/heater-1.json'), 'utf8')).toContain('6003')
    project.remove('heater-1')
    expect(await project.at(addresses)).toBe(copy)
    expect(existsSync(join(copy, 'devices/heater-1.json'))).toBe(false)
  })
})

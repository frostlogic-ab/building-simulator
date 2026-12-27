import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { BmsProject } from '../../src/main/bms-process'
import { DevicesOnNetwork } from '../../src/main/core-process'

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

const ids = () => project.devices().map(({ id }) => id)

const heater = (changes: object = {}) =>
  `${JSON.stringify({ device: 'heater-1', protocol: 'modbus-tcp', host: '127.0.0.1', port: 5023, points: [], ...changes }, null, 2)}\n`

describe('The project of the BMS', () => {
  it('gets a device with the address list that the core gave, and lets go of it', () => {
    project.add(heater())
    expect(ids()).toEqual(['ahu-1', 'heater-1', 'room-unit-1'])
    expect(readFileSync(join(folder, 'devices/heater-1.json'), 'utf8')).toBe(heater())
    project.add(heater({ port: 5024 }))
    expect(ids()).toHaveLength(3)

    project.remove('heater-1')
    expect(ids()).toEqual(['ahu-1', 'room-unit-1'])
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
      heater({ protocol: 'knx' }),
      heater({ protocol: 'bacnet-ip' }),
    ]) {
      expect(() => {
        project.add(text)
      }).toThrow()
    }
    expect(ids()).toEqual(['ahu-1', 'room-unit-1'])
  })

  it('keeps a device that the BMS needs', () => {
    expect(() => {
      project.remove('room-unit-1')
    }).toThrow('control.json of the BMS project uses a point of room-unit-1.')
    expect(ids()).toContain('room-unit-1')
  })

  it('reads a device over BACnet instead, and keeps everything that names it', async () => {
    const others = ['control.json', 'alarms.json', 'trends.json'].map((name) => join(folder, name))
    const before = others.map((file) => readFileSync(file, 'utf8'))
    const over = { protocol: 'bacnet-ip', host: '127.0.0.1', port: 47808, device_number: 1002 }
    project.add(JSON.stringify({ device: 'room-unit-1', ...over, points: [] }))
    expect(project.devices()).toEqual([
      { id: 'ahu-1', protocol: 'modbus-tcp' },
      { id: 'room-unit-1', protocol: 'bacnet-ip' },
    ])
    expect(others.map((file) => readFileSync(file, 'utf8'))).toEqual(before)

    // The device still speaks both, and each has an address of its own.
    const network = [
      '55001',
      'ahu-1 modbus-tcp 127.0.0.1:5021',
      'room-unit-1 modbus-tcp 127.0.0.1:5022',
      'room-unit-1 bacnet-ip 127.0.0.1:47808 device 1002',
    ]
    expect(await project.at(new DevicesOnNetwork(network))).toBe(folder)
    const elsewhere = network.map((it) => it.replace('47808 device 1002', '6100 device 1007'))
    const copy = await project.at(new DevicesOnNetwork(elsewhere))
    const read = (name: string) => JSON.parse(readFileSync(join(copy, name), 'utf8')) as unknown
    expect(read('devices/room-unit-1.json')).toMatchObject({ port: 6100, device_number: 1007 })
    // The BMS must search there too.
    expect(read('project.json')).toMatchObject({ bacnet: { router: '127.0.0.1:6100' } })
  })

  it('reads a device over OPC UA where it is in this run', async () => {
    project.add(heater({ protocol: 'opc-ua', port: 4842 }))
    expect(project.devices()).toContainEqual({ id: 'heater-1', protocol: 'opc-ua' })
    const network = ['heater-1 modbus-tcp 127.0.0.1:5023', 'heater-1 opc-ua 127.0.0.1:61000']
    const copy = await project.at(new DevicesOnNetwork(network))
    const list = readFileSync(join(copy, 'devices/heater-1.json'), 'utf8')
    expect(JSON.parse(list)).toMatchObject({ protocol: 'opc-ua', port: 61000 })
  })

  it('has the unit number of a device behind a gateway, and none of one that is not', async () => {
    const at = (place: string) =>
      new DevicesOnNetwork([`ahu-1 modbus-tcp 127.0.0.1:5021`, `heater-1 modbus-tcp ${place}`])
    project.add(heater({ port: 5022, unit_number: 3 }))
    expect(await project.at(at('127.0.0.1:5022 unit 3'))).toBe(folder)

    const read = async (place: string) => {
      const file = join(await project.at(at(place)), 'devices/heater-1.json')
      return JSON.parse(readFileSync(file, 'utf8')) as object
    }
    expect(await read('127.0.0.1:6100 unit 3')).toMatchObject({ port: 6100, unit_number: 3 })
    expect(await read('127.0.0.1:5022 unit 4')).toMatchObject({ port: 5022, unit_number: 4 })
    // Without its gateway it has a port of its own.
    expect(await read('127.0.0.1:5025')).not.toHaveProperty('unit_number')
  })

  it('has the same devices in the copy for other ports', async () => {
    const addresses = new DevicesOnNetwork([
      'ahu-1 modbus-tcp 127.0.0.1:6001',
      'heater-1 modbus-tcp 127.0.0.1:6003',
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

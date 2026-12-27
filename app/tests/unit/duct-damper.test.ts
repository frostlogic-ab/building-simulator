import { Color, MeshStandardNodeMaterial } from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import connectionsFile from '../../../templates/office/connections.json'
import equipmentFile from '../../../templates/office/equipment.json'
import roomsFile from '../../../templates/office/rooms.json'
import { Installation } from '../../src/renderer/equipment/installation'
import type { EquipmentModel, Readings } from '../../src/renderer/equipment/model'
import { lookOf, streamsOf, velocityOf } from '../../src/renderer/flows/streams'
import type { Materials } from '../../src/renderer/scene/materials'
import type { Connection, Equipment, Room } from '../../src/shared/api'

/** Stands in for the library, which needs a browser to load its images. */
const shared = new MeshStandardNodeMaterial({ color: new Color() })
const materials = new Proxy({} as Materials, { get: () => shared })

const office = {
  equipment: equipmentFile.equipment as unknown as Equipment[],
  connections: connectionsFile.connections as unknown as Connection[],
  rooms: roomsFile.rooms as unknown as Room[],
}

const installation = new Installation(materials)
installation.build(office)
const { connections, waysThroughParts } = installation
if (!connections) throw new Error('Nothing was built')
const { ways } = connections
const streams = streamsOf(ways, waysThroughParts, office.rooms)

function damper(id: string): EquipmentModel {
  const found = installation.get(id)
  if (!found) throw new Error(`${id} is missing`)
  return found
}

/** All that a damper reports is how far open it is. */
const open = (percent: number): Readings => ({
  number: (point) => (point.endsWith('/damper') ? percent : undefined),
  isOn: () => false,
})

describe('a damper in the duct of a room', () => {
  it('turns its blade from across the air to along it', () => {
    const unit = damper('supply-damper-2')
    const blade = unit.object.getObjectByName('blade')
    if (!blade) throw new Error('It has no blade')
    for (const [percent, angle] of [
      [0, Math.PI / 2],
      [50, Math.PI / 4],
      [100, 0],
    ] as const) {
      unit.update(open(percent), 10)
      expect(blade.rotation.z).toBeCloseTo(angle)
      expect(installation.describe()).toContain(
        `Supply air damper, meeting room: damper ${String(percent)} % open`,
      )
    }
  })

  it('is as wide as its largest flow needs', () => {
    const radius = (id: string) => streams.find(({ flow }) => flow === `${id}/damper/air`)?.radius
    // 252 l/s and 108 l/s
    expect((radius('supply-damper-1') ?? 0) / (radius('supply-damper-2') ?? 1)).toBeCloseTo(
      Math.sqrt(252 / 108),
    )
  })

  it('has a duct from the unit and one to the beam in the room, that end at its ports', () => {
    const { ports } = damper('supply-damper-2')
    for (const [duct, end, port] of [
      ['supply-air-meeting-room', -1, 'air-in'],
      ['chilled-beam-4-supply-air-duct', 0, 'air-out'],
    ] as const) {
      const at = ways.get(duct)?.route.at(end)
      const wanted = ports[port]?.at
      if (!at || !wanted) throw new Error(`${duct} is not drawn`)
      expect(Math.hypot(...at.map((it, i) => it - (wanted[i] ?? 0)))).toBeLessThan(0.01)
    }
  })

  it('has a stream that grows with the flow, as fast as the air really is', () => {
    const stream = streams.find(({ flow }) => flow === 'supply-damper-2/damper/air')
    if (!stream) throw new Error('It has no stream')
    const [little, much] = [lookOf(stream, 54), lookOf(stream, 108)]
    expect(much.speed).toBeCloseTo(2 * little.speed)
    expect(much.strength).toBeGreaterThan(little.strength)
    // It is made for 5 m/s at its largest flow.
    expect(velocityOf('air', much.speed)).toBeCloseTo(5)
  })
})

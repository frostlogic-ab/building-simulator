import { Box3, MeshStandardNodeMaterial, Vector3 } from 'three/webgpu'
import { describe, expect, it } from 'vitest'
import template from '../../../core/data/new-equipment.json'
import schema from '../../../equipment/schema/equipment.schema.json'
import { canAssemble } from '../../src/renderer/equipment/assembled'
import { createEquipment } from '../../src/renderer/equipment/installation'
import { inLibrary, ownLibrary } from '../../src/renderer/equipment/library'
import type { Readings } from '../../src/renderer/equipment/model'
import { PARTS } from '../../src/renderer/equipment/parts'
import { type EquipmentType, typeIn, TYPES } from '../../src/renderer/equipment/type'
import type { Materials } from '../../src/renderer/scene/materials'
import { problemsTitle } from '../../src/renderer/ui/equipment-problems'
import type { Equipment } from '../../src/shared/api'

const plain = new MeshStandardNodeMaterial()
const materials = new Proxy({}, { get: () => plain }) as Materials
const heater = template as unknown as EquipmentType

const equipment: Equipment = {
  id: 'mine-1',
  name: 'Mine',
  type: 'mine',
  position: { x_m: 0, y_m: 0, z_m: 0 },
  rotation_deg: 0,
}

const withLook = (look: Partial<EquipmentType['look']>, more: Partial<EquipmentType> = {}) => ({
  ...heater,
  ...more,
  look: { ...heater.look, ...look },
})

function sizeOf(type: EquipmentType): Vector3 {
  const { object } = createEquipment(equipment, type, materials)
  return new Box3().setFromObject(object).getSize(new Vector3())
}

const shape = (name: string, x: number, y: number, z: number, part?: string) => ({
  shape: name,
  position: { x_m: x, y_m: y, z_m: z },
  ...(part !== undefined && { part }),
})

/** These need no rack around them. */
const ALONE = [
  'casing',
  'ceiling-panel',
  'control-cabinet',
  'controller-box',
  'frame',
  'mast',
  'radiator',
  'server-rack',
  'wall-unit',
]

describe('The look of own equipment', () => {
  it('uses only the names that the core lets through', () => {
    const names = (schema.$defs.ShapeName.oneOf as { enum?: string[]; const?: string }[]).flatMap(
      (it) => it.enum ?? it.const ?? [],
    )
    expect(names).toEqual(expect.arrayContaining(Object.keys(PARTS)))
  })

  it.each(Object.keys(PARTS))('stays in its box with the part %s', (name) => {
    const type = withLook({ shapes: [shape(name, 0.05, -0.02, 0.35)] })
    expect(canAssemble(type)).toBe(true)
    const { width_m: width, height_m: height, depth_m: depth } = type.look.size
    const { x, y, z } = sizeOf(type)
    for (const [is, most] of [
      [x, width],
      [y, height],
      [z, depth],
    ] as const) {
      expect(is).toBeLessThan(most + 0.005)
      // A rack shows the whole box, unless the part carries the others or hangs on a wall.
      if (!ALONE.includes(name)) expect(is).toBeGreaterThan(most - 0.005)
    }
  })

  it('is a plain box of the right size without shapes, also for a single heater', () => {
    const size = { width_m: 0.3, depth_m: 0.2, height_m: 1.1 }
    const { x, y, z } = sizeOf(withLook({ size, shapes: [] }))
    expect(x).toBeCloseTo(0.3, 1)
    expect(y).toBeCloseTo(1.1, 1)
    expect(z).toBeCloseTo(0.2, 1)
  })

  it('leaves out what the app cannot draw yet', () => {
    expect(canAssemble(withLook({ shapes: [shape('chiller', 0, 0, 0.3)] }))).toBe(false)
  })

  it('turns a fan as fast as its actuator says, and tells so', () => {
    const type = withLook({ shapes: [shape('fan', 0, 0, 0.4, 'element')] })
    const model = createEquipment(equipment, type, materials)
    const readings = (percent: number): Readings => ({ number: () => percent, isOn: () => false })
    expect(model.describe()).toBe('Mine: element standing still')
    model.update(readings(80), 0.1)
    expect(model.describe()).toBe('Mine: element turning')
  })

  it('joins ducts at the sides and pipes at the top', () => {
    const port = (id: string, medium: string, direction: string) => ({ id, medium, direction })
    const connections = [
      port('air-in', 'air', 'in'),
      port('air-out', 'air', 'out'),
      port('supply', 'water', 'in'),
    ]
    const { ports } = createEquipment(equipment, withLook({}, { connections }), materials)
    const { width_m: width, height_m: height } = heater.look.size
    expect(ports['air-in']).toMatchObject({ at: [-width / 2, height / 2, 0], towards: [-1, 0, 0] })
    expect(ports['air-out']).toMatchObject({ at: [width / 2, height / 2, 0], towards: [1, 0, 0] })
    expect(ports['supply']?.towards).toEqual([0, 1, 0])
  })

  // Somebody can begin with a copy of the air handling unit, and take parts away.
  it('can be a casing with any parts in it', () => {
    const ahu = TYPES['ahu']
    if (!ahu) throw new Error('There is no air handling unit')
    const { shapes } = ahu.look
    for (const left of [shapes, shapes.slice(0, 1), shapes.slice(0, 3), shapes.slice(1)]) {
      const type = { ...ahu, look: { ...ahu.look, shapes: left } }
      expect(() => createEquipment(equipment, type, materials)).not.toThrow()
    }
  })
})

describe('The types of a building', () => {
  const model = {
    own_equipment_types: {
      'smart-heater': JSON.stringify({ ...template, name: 'Smart heater' }),
      hidden: JSON.stringify({ ...template, placeable: false }),
    },
  }

  it('are those of the app and those of the user', () => {
    expect(typeIn(model, 'ahu')).toBe(TYPES['ahu'])
    expect(typeIn(model, 'hidden')?.look).toEqual(template.look)
    // The same as long as the core sends no other one.
    expect(typeIn(model, 'hidden')).toBe(typeIn(model, 'hidden'))
    expect(typeIn({}, 'smart-heater')).toBeUndefined()
  })

  it('are in the library when they can be placed', () => {
    const own = ownLibrary(model)
    expect(own.map(({ id, summary, obstacle }) => [id, summary, obstacle])).toEqual([
      ['smart-heater', '2 kW, thermostat', ''],
    ])
    expect(inLibrary(model, 'smart-heater')?.name).toBe('Smart heater')
    expect(inLibrary(model, 'electric-heater')?.name).toBe('Electric heater')
    expect(inLibrary({}, 'smart-heater')).toBeUndefined()
  })

  it('have mistakes that are counted', () => {
    expect(problemsTitle(1)).toBe('Your own equipment has a mistake')
    expect(problemsTitle(3)).toBe('Your own equipment has 3 mistakes')
  })
})

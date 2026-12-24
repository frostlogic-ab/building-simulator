import type { Equipment, PointInfo, PointValues } from '../../src/shared/api'

const equipment: Equipment = {
  id: 'fog-1',
  name: 'Fog machine',
  type: 'fog-machine',
  room: 'room-1',
  position: { x_m: 1, y_m: 1, z_m: 0 },
  rotation_deg: 0,
}

/** In the order of the core, which sorts them by id. */
const points: PointInfo[] = [
  {
    id: 'fog-1/fog-density',
    kind: 'sensor',
    writable: false,
    range: { unit: 'g/m³', min: 0, max: 200 },
  },
  {
    id: 'fog-1/fog-density-setpoint',
    kind: 'setpoint',
    writable: true,
    range: { unit: 'g/m³', min: 0, max: 200 },
  },
  { id: 'fog-1/nozzle', kind: 'actuator', writable: false, range: { unit: '%', min: 0, max: 100 } },
  { id: 'fog-1/on', kind: 'setpoint', writable: true },
  { id: 'fog-1/tank-empty-alarm', kind: 'status', writable: false },
  { id: 'fog-1/tank-level', kind: 'sensor', writable: false, range: { unit: 'l', min: 0, max: 5 } },
]

const values: Record<string, PointValues> = {
  'fog-1/fog-density': { true_value: 42.4, measured: 44 },
  'fog-1/fog-density-setpoint': { commanded: 60 },
  'fog-1/nozzle': { commanded: 75, true_value: 50, measured: 49, decider: 'auto' },
  'fog-1/on': { commanded: true },
  'fog-1/tank-empty-alarm': { measured: false },
  'fog-1/tank-level': { true_value: 3.206, measured: 3.2 },
}

/** A type of equipment that is not in the library, and that no code knows. */
export const fogMachine = { equipment, points, values }

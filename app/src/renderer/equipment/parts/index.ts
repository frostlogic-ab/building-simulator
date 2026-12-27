import { makeCasing } from './casing'
import { makeCeilingPanel } from './ceiling-panel'
import { makeCoil } from './coil'
import { makeController } from './controller'
import { makeDamper } from './damper'
import { makeDuctDamper } from './duct-damper'
import { makeFan } from './fan'
import { makeFilter } from './filter'
import { makeFrame } from './frame'
import { makeGauge } from './gauge'
import { makeHeatMeter } from './heat-meter'
import type { MakePart } from './part'
import { makePlates } from './plates'
import { makePump } from './pump'
import { makeRadiator, makeRadiatorValve } from './radiator'
import { makeServerRack } from './server-rack'
import { makeTank } from './tank'
import { makeCheckValve, makeValve } from './valve'
import { makeVessel } from './vessel'
import { makeWallUnit } from './wall-unit'
import { makeWaterMeter } from './water-meter'
import { makeAnemometer, makeMast, makeSunSensor, makeWeatherScreen } from './weather'
import { makeWheel } from './wheel'

/** All parts, by the names that `look.shapes` in an equipment.json uses. */
export const PARTS = {
  casing: makeCasing,
  damper: makeDamper,
  'duct-damper': makeDuctDamper,
  filter: makeFilter,
  wheel: makeWheel,
  fan: makeFan,
  coil: makeCoil,
  valve: makeValve,
  'check-valve': makeCheckValve,
  gauge: makeGauge,
  pump: makePump,
  tank: makeTank,
  'controller-box': makeController,
  frame: makeFrame,
  'plate-heat-exchanger': makePlates,
  'expansion-vessel': makeVessel,
  'heat-meter': makeHeatMeter,
  'water-meter': makeWaterMeter,
  radiator: makeRadiator,
  'radiator-valve': makeRadiatorValve,
  'ceiling-panel': makeCeilingPanel,
  'server-rack': makeServerRack,
  'wall-unit': makeWallUnit,
  mast: makeMast,
  'weather-screen': makeWeatherScreen,
  anemometer: makeAnemometer,
  'sun-sensor': makeSunSensor,
} satisfies Record<string, MakePart>

export type PartName = keyof typeof PARTS

/** Whether the app can draw a part with this name. */
export const isPart = (name: string): name is PartName => Object.hasOwn(PARTS, name)

/** The part with this name. It fails for a name that the app does not know. */
export function partNamed(name: string): MakePart {
  if (isPart(name)) return PARTS[name]
  throw new Error(`There is no 3D part "${name}". Use: ${Object.keys(PARTS).join(', ')}`)
}

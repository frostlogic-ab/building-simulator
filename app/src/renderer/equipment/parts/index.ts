import { makeAxialFan } from './axial-fan'
import { makeCasing } from './casing'
import { makeCeilingPanel } from './ceiling-panel'
import { makeChilledBeam } from './chilled-beam'
import { makeCoil } from './coil'
import { makeCompressor } from './compressor'
import { makeControlCabinet } from './control-cabinet'
import { makeController } from './controller'
import { makeDamper } from './damper'
import { makeDuctDamper } from './duct-damper'
import { makeEvaporator } from './evaporator'
import { makeExpansionValve } from './expansion-valve'
import { makeFan } from './fan'
import { makeFilter } from './filter'
import { makeFrame } from './frame'
import { makeGauge } from './gauge'
import { makeHeatMeter } from './heat-meter'
import { makeHeatingRods } from './heating-rods'
import { makeLamp } from './lamp'
import { makeOilSeparator } from './oil-separator'
import type { MakePart } from './part'
import { makePistonCompressor } from './piston-compressor'
import { makePlates } from './plates'
import { makePump } from './pump'
import { makeRadiator, makeRadiatorValve } from './radiator'
import { makeReceiver } from './receiver'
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
  compressor: makeCompressor,
  'piston-compressor': makePistonCompressor,
  'oil-separator': makeOilSeparator,
  'control-cabinet': makeControlCabinet,
  lamp: makeLamp,
  'expansion-valve': makeExpansionValve,
  receiver: makeReceiver,
  evaporator: makeEvaporator,
  'axial-fan': makeAxialFan,
  'heating-rods': makeHeatingRods,
  'chilled-beam': makeChilledBeam,
} satisfies Record<string, MakePart>

export type PartName = keyof typeof PARTS

/** Whether the app can draw a part with this name. */
export const isPart = (name: string): name is PartName => Object.hasOwn(PARTS, name)

/** The part with this name. It fails for a name that the app does not know. */
export function partNamed(name: string): MakePart {
  if (isPart(name)) return PARTS[name]
  throw new Error(`There is no 3D part "${name}". Use: ${Object.keys(PARTS).join(', ')}`)
}

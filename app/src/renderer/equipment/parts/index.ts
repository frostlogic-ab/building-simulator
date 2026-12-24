import { makeCasing } from './casing'
import { makeCoil } from './coil'
import { makeController } from './controller'
import { makeDamper } from './damper'
import { makeFan } from './fan'
import { makeFilter } from './filter'
import { makeGauge } from './gauge'
import type { MakePart } from './part'
import { makePump } from './pump'
import { makeValve } from './valve'
import { makeWheel } from './wheel'

/** All parts, by the names that `look.shapes` in an equipment.json uses. */
export const PARTS = {
  casing: makeCasing,
  damper: makeDamper,
  filter: makeFilter,
  wheel: makeWheel,
  fan: makeFan,
  coil: makeCoil,
  valve: makeValve,
  gauge: makeGauge,
  pump: makePump,
  'controller-box': makeController,
} satisfies Record<string, MakePart>

export type PartName = keyof typeof PARTS

/** The part with this name. It fails for a name that the app does not know. */
export function partNamed(name: string): MakePart {
  if (Object.hasOwn(PARTS, name)) return PARTS[name as PartName]
  throw new Error(`There is no 3D part "${name}". Use: ${Object.keys(PARTS).join(', ')}`)
}

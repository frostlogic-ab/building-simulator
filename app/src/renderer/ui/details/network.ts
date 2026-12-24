import type { PointAddress, PointId, PointValues, Value } from '../../../shared/api'
import type { Building } from '../../state/building'
import { formatNumber } from '../format'
import { formatValue, NOTHING, words } from './words'

/** One register of a device. */
export interface RegisterRow {
  readonly id: PointId
  readonly register: string
  readonly name: string
  readonly access: 'read' | 'write'
  /** What a program reads there now. Nothing is given when only the program of the device knows. */
  readonly value?: string
}

/** How a program on this computer reaches a device. */
export interface NetworkInWords {
  /** For example `modbus-tcp`. */
  readonly protocol: string
  readonly protocolName: string
  readonly address: string
  readonly answers: boolean
  /** Who answers for the device: its own program, or else the simulator. */
  readonly own: boolean
  readonly rows: readonly RegisterRow[]
}

const PROTOCOLS: Partial<Record<string, string>> = { 'modbus-tcp': 'Modbus TCP' }

/**
 * Gives nothing for equipment without points on the network. The core serves the devices, or runs
 * their programs, so none answers when it does not run any more.
 */
export function networkInWords(
  { model, points, silent }: Building,
  equipment: string,
  isRunning: boolean,
): NetworkInWords | undefined {
  const list = model.network.find(({ device }) => device === equipment)
  if (!list) return undefined
  const own = list.own_server === true
  return {
    protocol: list.protocol,
    protocolName: PROTOCOLS[list.protocol] ?? list.protocol,
    address: `${list.host}:${String(list.port)}`,
    answers: isRunning && !silent.includes(equipment),
    own,
    rows: list.points.map((it) => {
      const id = `${equipment}/${it.point}`
      return {
        id,
        register: String(it.register),
        name: words(it.point),
        access: it.access === 'read' ? 'read' : 'write',
        ...(!own && { value: registerValue(it, valueThere(it, points.get(id) ?? {})) }),
      }
    }),
  }
}

/** A register that can be written gives back what is asked for, and never what is true. */
const valueThere = ({ access }: PointAddress, { measured, commanded }: PointValues) =>
  access === 'read' ? (measured ?? commanded) : commanded

/** With as many decimals as the register has. */
function registerValue({ scale, unit }: PointAddress, value: Value | undefined): string {
  if (typeof value !== 'number')
    return value === undefined ? NOTHING : formatValue(value, undefined)
  const decimals = Math.max(0, Math.ceil(-Math.log10(scale)))
  return `${formatNumber(value, decimals)} ${unit ?? ''}`.trimEnd()
}

import type { AddressList, Project } from '../../../shared/bms-api'
import { PROTOCOLS } from './words'

/** A device that answered a search. */
export interface FoundDevice {
  readonly list: AddressList
  readonly name: string
  /** For example "device 1005, 4 points", or "127.0.0.1:4852, 1 point" over OPC UA. */
  readonly about: string
  /** What the BMS has to do with it already. Empty when it is new. */
  readonly note: string
  /** Whether there is something to add or to change. */
  readonly canAdd: boolean
}

/**
 * What a search found, the new ones first. The BMS may know some of them, also over another
 * protocol.
 */
export function foundInWords(found: readonly AddressList[], project: Project): FoundDevice[] {
  const all = found.map((list): FoundDevice => {
    const number = list.device_number
    const count = list.points.length
    const points = count === 1 ? '1 point' : `${String(count)} points`
    const address = `${list.host}:${String(list.port)}`
    const about = `${number === undefined ? address : `device ${String(number)}`}, ${points}`
    const { devices } = project
    // Over BACnet the number says which it is, and otherwise the address does.
    const isSame = (it: Project['devices'][number]) =>
      number === undefined ? it.address === address : it.device_number === number
    const same = devices.find((it) => it.protocol === list.protocol && isSame(it))
    const known = devices.find(({ id }) => id === list.device)
    const note = same
      ? 'In the BMS already'
      : known
        ? `The BMS reads it over ${PROTOCOLS[known.protocol]} now. ` +
          'Trends, schedules and alarms go on when that changes.'
        : ''
    return { list, name: list.name, about, note, canAdd: same === undefined && count > 0 }
  })
  const rank = ({ canAdd, note }: FoundDevice) => (canAdd ? (note === '' ? 0 : 1) : 2)
  return all.sort((a, b) => rank(a) - rank(b))
}

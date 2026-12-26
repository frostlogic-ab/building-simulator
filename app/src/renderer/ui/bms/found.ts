import type { AddressList, Project } from '../../../shared/bms-api'
import { PROTOCOLS } from './words'

/** A device that answered a search. */
export interface FoundDevice {
  readonly list: AddressList
  readonly name: string
  /** For example "device 1005, 4 points". */
  readonly about: string
  /** What the BMS has to do with it already. Empty when it is new. */
  readonly note: string
  /** Whether there is something to add or to change. */
  readonly canAdd: boolean
}

/** What a search found, the new ones first. The BMS may know some of them, also over Modbus. */
export function foundInWords(found: readonly AddressList[], project: Project): FoundDevice[] {
  const all = found.map((list): FoundDevice => {
    const number = list.device_number
    const count = list.points.length
    const points = count === 1 ? '1 point' : `${String(count)} points`
    const about = `device ${String(number ?? '')}, ${points}`
    const { devices } = project
    const same = devices.find((it) => it.protocol === list.protocol && it.device_number === number)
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

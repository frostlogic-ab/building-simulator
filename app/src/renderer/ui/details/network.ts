import type {
  AddressList,
  Equipment,
  PointAddress,
  PointId,
  PointValues,
  ProtocolName,
  Value,
} from '../../../shared/api'
import type { Building } from '../../state/building'
import { formatNumber } from '../format'
import { formatValue, NOTHING, words } from './words'

type RegisterAddress = Extract<PointAddress, { register: number }>
type ObjectAddress = Extract<PointAddress, { instance: number }>
type NodeAddress = Extract<PointAddress, { node_id: string }>

/** One register, object or node of a device. */
export interface PointRow {
  readonly id: PointId
  /** For example `30003`, `AV:1` or `s=supply-air`. */
  readonly place: string
  readonly name: string
  readonly access: 'read' | 'write'
  /** What a program reads there now. Nothing is given when only the program of the device knows. */
  readonly value?: string
}

/** A protocol that a device speaks, or could speak. */
export interface ProtocolRow {
  readonly id: ProtocolName
  readonly name: string
  readonly isOn: boolean
  /** Where a program on this computer finds the device. Empty when there is no such place. */
  readonly address: string
  /** Where one on another computer finds it. Empty when none can. */
  readonly addressForOthers: string
  /** Why it cannot be reached, although it should be. */
  readonly problem: string
}

/** How a program reaches a device. */
export interface NetworkInWords {
  readonly protocols: readonly ProtocolRow[]
  /** Whether the user can choose what it speaks. */
  readonly canChoose: boolean
  readonly answers: boolean
  /** Who answers for the device: its own program, or else the simulator. */
  readonly own: boolean
  /** The protocol that the rows are for. There is none when it speaks none. */
  readonly shown?: ProtocolName
  /** What its places are called. */
  readonly placeName: string
  readonly rows: readonly PointRow[]
}

/** Every protocol that the simulator knows, in the order in which they are shown. */
export const PROTOCOLS: Record<ProtocolName, string> = {
  'modbus-tcp': 'Modbus TCP',
  'bacnet-ip': 'BACnet/IP',
  'opc-ua': 'OPC UA',
}

/** What each protocol calls the place of a point. */
const PLACES: Record<ProtocolName, string> = {
  'modbus-tcp': 'Register',
  'bacnet-ip': 'Object',
  'opc-ua': 'Node',
}

/** As most BACnet tools write them. */
const OBJECTS: Partial<Record<string, string>> = {
  'analog-input': 'AI',
  'analog-value': 'AV',
  'binary-input': 'BI',
  'binary-value': 'BV',
  'multi-state-input': 'MSI',
  'multi-state-value': 'MSV',
}

/**
 * Gives nothing for equipment without points on the network. `chosen` is the protocol to show the
 * points of, if the device speaks it. The core serves the devices, or runs their programs, so none
 * answers when it does not run any more.
 */
export function networkInWords(
  { model, points, silent, not_served = [] }: Building,
  equipment: string,
  isRunning: boolean,
  chosen?: ProtocolName,
): NetworkInWords | undefined {
  const lists = model.network.filter(({ device }) => device === equipment)
  const problems = not_served.filter(({ device }) => device === equipment)
  // One that speaks nothing is in no list, but then a person has chosen that.
  const hasChoice = (it: Equipment) => it.id === equipment && it.protocols !== undefined
  if (lists.length + problems.length === 0 && !model.equipment.some(hasChoice)) return undefined

  const own = lists.some((it) => it.own_server === true)
  const names = Object.keys(PROTOCOLS) as ProtocolName[]
  const protocols = names.map((id): ProtocolRow => {
    const list = lists.find(({ protocol }) => protocol === id)
    const problem = problems.find(({ protocol }) => protocol === id)
    return {
      id,
      name: PROTOCOLS[id],
      isOn: list !== undefined || problem !== undefined,
      address: list ? addressOf(list, list.host) : '',
      addressForOthers: list?.network_host === undefined ? '' : addressOf(list, list.network_host),
      problem: problem ? problemInWords(problem) : '',
    }
  })
  const list = lists.find(({ protocol }) => protocol === chosen) ?? lists[0]
  return {
    // Its own program decides what it speaks, and that is all there is to say.
    protocols: own ? protocols.filter(({ isOn }) => isOn) : protocols,
    canChoose: !own,
    answers: isRunning && lists.length > 0 && !silent.includes(equipment),
    own,
    ...(list && { shown: list.protocol }),
    placeName: list ? PLACES[list.protocol] : '',
    rows: (list?.points ?? []).map((it) => {
      const id = `${equipment}/${it.point}`
      const access = it.access === 'read' ? 'read' : 'write'
      const row = { id, place: placeOf(it), name: words(it.point), access } as const
      return own ? row : { ...row, value: valueInWords(it, valueThere(it, points.get(id) ?? {})) }
    }),
  }
}

/** For example `127.0.0.1:5021`, or `Device 1002 at 127.0.0.1:47808`. */
export function addressOf({ device_number, port }: AddressList, host: string): string {
  const address = `${host}:${String(port)}`
  return device_number === undefined ? address : `Device ${String(device_number)} at ${address}`
}

const problemInWords = (it: { only_from_network: boolean; reason: string }): string =>
  `${it.only_from_network ? 'Other computers cannot reach it' : 'It cannot be reached'}: ${it.reason}.`

function placeOf(it: PointAddress): string {
  if ('register' in it) return String(it.register)
  // Every node of a device is in the same namespace, and the file has all of the id.
  if ('node_id' in it) return it.node_id.replace(/^ns=\d+;/, '')
  return `${OBJECTS[it.object_type] ?? it.object_type}:${String(it.instance)}`
}

/** What can be written gives back what is asked for, and never what is true. */
const valueThere = ({ access }: PointAddress, { measured, commanded }: PointValues) =>
  access === 'read' ? (measured ?? commanded) : commanded

function valueInWords(it: PointAddress, value: Value | undefined): string {
  if (typeof value !== 'number')
    return value === undefined ? NOTHING : formatValue(value, undefined)
  const decimals = 'register' in it ? decimalsOfRegister(it) : decimalsOf(it)
  return `${formatNumber(value, decimals)} ${it.unit ?? ''}`.trimEnd()
}

/** As many as the register has. */
const decimalsOfRegister = ({ scale }: RegisterAddress): number =>
  Math.max(0, Math.ceil(-Math.log10(scale)))

/** An object or a node has all of them. More than a register has would only be noise. */
function decimalsOf({ min, max, states = [] }: ObjectAddress | NodeAddress): number {
  if (states.length > 0) return 0
  return max - min < 10 ? 2 : 1
}

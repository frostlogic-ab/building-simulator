import type {
  AddressList,
  DeviceBehind,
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

/** One register, object or node of a device, or one device behind a gateway. */
export interface PointRow {
  readonly id: PointId
  /** For example `30003`, `AV:1` or `s=supply-air`, or the unit number of the device. */
  readonly place: string
  readonly name: string
  /** A device behind a gateway has none. */
  readonly access?: 'read' | 'write'
  /**
   * What a program reads there now, or whether the device answers. Nothing is given when only the
   * program of the device knows.
   */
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
  /** The name of the gateway that it is behind. */
  readonly behind?: string
  /** Whether it is a gateway. The rows are then the devices behind it. */
  readonly isGateway?: true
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
  building: Building,
  equipment: string,
  isRunning: boolean,
  chosen?: ProtocolName,
): NetworkInWords | undefined {
  const { model, points, silent, not_served = [] } = building
  const { devices = [] } = model.equipment.find(({ id }) => id === equipment) ?? {}
  if (devices.length > 0) return gatewayInWords(building, equipment, devices, isRunning)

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
  const gateway = lists.find((it) => it.gateway !== undefined)?.gateway
  return {
    // Its own program decides what it speaks, and that is all there is to say.
    protocols: own ? protocols.filter(({ isOn }) => isOn) : protocols,
    canChoose: !own,
    answers: isRunning && lists.length > 0 && !silent.includes(equipment),
    own,
    ...(list && { shown: list.protocol }),
    placeName: list ? PLACES[list.protocol] : '',
    ...(gateway !== undefined && { behind: equipmentName(building, gateway) }),
    rows: (list?.points ?? []).map((it) => {
      const id = `${equipment}/${it.point}`
      const access = it.access === 'read' ? 'read' : 'write'
      const row = { id, place: placeOf(it), name: words(it.point), access } as const
      return own ? row : { ...row, value: valueInWords(it, valueThere(it, points.get(id) ?? {})) }
    }),
  }
}

/** A gateway has a port and no points. What it has is the devices behind it. */
function gatewayInWords(
  building: Building,
  gateway: string,
  devices: readonly DeviceBehind[],
  isRunning: boolean,
): NetworkInWords {
  const { model, silent, not_served = [] } = building
  const lists = model.network.filter((it) => it.gateway === gateway)
  const [first] = lists
  // They have the port together, so what is wrong with it is the same for all of them.
  const problem = not_served.find(
    (it) => it.protocol === 'modbus-tcp' && devices.some(({ device }) => device === it.device),
  )
  const stateOf = (device: string) => {
    if (!lists.some((it) => it.device === device)) return 'Off'
    return isRunning && !silent.includes(device) ? 'Answers' : 'Silent'
  }
  const others = first?.network_host
  return {
    protocols: [
      {
        id: 'modbus-tcp',
        name: PROTOCOLS['modbus-tcp'],
        isOn: true,
        address: first ? placeInNetwork(first.host, first.port) : '',
        addressForOthers: first && others !== undefined ? placeInNetwork(others, first.port) : '',
        problem: problem ? problemInWords(problem) : '',
      },
    ],
    canChoose: false,
    answers: isRunning && first !== undefined && !silent.includes(gateway),
    own: false,
    shown: 'modbus-tcp',
    placeName: 'Unit',
    rows: [...devices]
      .sort((a, b) => a.unit_number - b.unit_number)
      .map(({ unit_number, device }) => ({
        id: device,
        place: String(unit_number),
        name: equipmentName(building, device),
        value: stateOf(device),
      })),
    isGateway: true,
  }
}

const equipmentName = ({ model }: Building, id: string): string =>
  model.equipment.find((it) => it.id === id)?.name ?? id

const placeInNetwork = (host: string, port: number): string => `${host}:${String(port)}`

/**
 * For example `127.0.0.1:5021`, `Unit 3 at 127.0.0.1:5022` behind a gateway, or
 * `Device 1002 at 127.0.0.1:47808`.
 */
export function addressOf(list: AddressList, host: string): string {
  const address = placeInNetwork(host, list.port)
  if (list.unit_number !== undefined) return `Unit ${String(list.unit_number)} at ${address}`
  if (list.device_number !== undefined) return `Device ${String(list.device_number)} at ${address}`
  return address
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

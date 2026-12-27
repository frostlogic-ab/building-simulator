import type {
  Message,
  ObjectType,
  NodeValue,
  ObjectValue,
  OpcUaService,
  Place,
  Project,
  Request,
  Service,
  Table,
} from '../../../shared/bms-api'
import { formatClock, formatValue, nameOf } from './words'

/** One request of the BMS, and what came of it. */
export interface RequestInWords {
  readonly time: string
  readonly device: string
  /** For example "FC04 read 30001 to 30015", or "ReadProperty AI:1 present-value". */
  readonly request: string
  /** For example "→ 21.3 °C", or "no answer" with the reason. */
  readonly answer: string
  readonly hasFailed: boolean
}

type OfModbus = Extract<Message, { protocol: 'modbus-tcp' }>
type OfBacnet = Extract<Message, { protocol: 'bacnet-ip' }>
type OfOpcUa = Extract<Message, { protocol: 'opc-ua' }>
type Device = Project['devices'][number]
type InWords = Pick<RequestInWords, 'request' | 'answer'>

/** The number that people and most programs use for the first register of a table. */
const FIRST: Record<Table, number> = { input: 30001, holding: 40001 }

/** What the protocol calls each way to read. A write is always 06. */
const READ: Record<Table, string> = { input: 'FC04', holding: 'FC03' }

/** The names that people who know BACnet use. */
const SERVICES: Record<Service, string> = {
  'who-is': 'Who-Is',
  'read-property': 'ReadProperty',
  'read-property-multiple': 'ReadPropertyMultiple',
  'subscribe-cov': 'SubscribeCOV',
  'subscribe-cov-property': 'SubscribeCOVProperty',
  'write-property': 'WriteProperty',
  'cov-notification': 'COVNotification',
}
const OPC_UA_SERVICES: Record<OpcUaService, string> = {
  'get-endpoints': 'GetEndpoints',
  'create-session': 'CreateSession',
  'create-subscription': 'CreateSubscription',
  'create-monitored-items': 'CreateMonitoredItems',
  publish: 'Publish',
  read: 'Read',
  write: 'Write',
}
const OBJECTS: Record<ObjectType, string> = {
  'analog-input': 'AI',
  'analog-output': 'AO',
  'analog-value': 'AV',
  'binary-input': 'BI',
  'binary-output': 'BO',
  'binary-value': 'BV',
  'multi-state-input': 'MSI',
  'multi-state-output': 'MSO',
  'multi-state-value': 'MSV',
}

/** How many values of one answer are written out. */
const SHOWN_VALUES = 3

export function requestInWords(request: Request, project: Project): RequestInWords {
  const { message, answered, problem } = request
  const device = project.devices.find(({ id }) => id === request.device)
  const inWords = messageInWords(message, device)
  return {
    time: formatClock(request.time_ms, project.time_zone),
    device: nameOf(request.device),
    request: inWords.request,
    answer: problem === undefined ? `→ ${inWords.answer}` : failure(answered, problem),
    hasFailed: problem !== undefined,
  }
}

function messageInWords(message: Message, device: Device | undefined): InWords {
  switch (message.protocol) {
    case 'modbus-tcp':
      return modbusInWords(message, device)
    case 'bacnet-ip':
      return bacnetInWords(message, device)
    case 'opc-ua':
      return opcUaInWords(message, device)
  }
}

function modbusInWords(message: OfModbus, device: Device | undefined): InWords {
  const { action, table, address, count, registers = [] } = message
  const first = FIRST[table] + address
  const values = registers.map((register, index) =>
    valueIn(register, device, table, address + index),
  )
  const range = count > 1 ? `${String(first)} to ${String(first + count - 1)}` : String(first)
  return action === 'read'
    ? { request: `${READ[table]} read ${range}`, answer: listed(values) }
    : { request: `FC06 write ${range} = ${values.join()}`, answer: 'accepted' }
}

function bacnetInWords(message: OfBacnet, device: Device | undefined): InWords {
  const { service, objects, priority } = message
  const name = SERVICES[service]
  const [object] = objects
  const what =
    object && objects.length === 1
      ? `${OBJECTS[object.object_type]}:${String(object.instance)} present-value`
      : `present-value of ${String(objects.length)} objects`
  switch (service) {
    case 'who-is':
      return { request: `${name} ${String(device?.device_number ?? '')}`.trim(), answer: 'I-Am' }
    case 'subscribe-cov':
    case 'subscribe-cov-property':
      return { request: `${name} ${what}`, answer: 'accepted' }
    case 'write-property': {
      const value = object?.value === undefined ? 'NULL' : presentValue(object, device)
      const at = priority === undefined ? '' : ` at priority ${String(priority)}`
      return { request: `${name} ${what} = ${value}${at}`, answer: 'accepted' }
    }
    default: {
      const answer = listed(objects.map((it) => presentValue(it, device)))
      return { request: `${name} ${what}`, answer }
    }
  }
}

function opcUaInWords({ service, nodes }: OfOpcUa, device: Device | undefined): InWords {
  const [node] = nodes
  const what = node && nodes.length === 1 ? node.node_id : `${String(nodes.length)} nodes`
  const name = [OPC_UA_SERVICES[service], nodes.length > 0 ? what : ''].filter(Boolean).join(' ')
  const values = nodes.map((it) => nodeValue(it, device))
  switch (service) {
    case 'read':
    case 'publish':
      return { request: name, answer: listed(values) }
    case 'write':
      return { request: `${name} = ${values.join()}`, answer: 'accepted' }
    default:
      return { request: name, answer: 'accepted' }
  }
}

function failure(answered: boolean, problem: string): string {
  if (answered) return `refused: ${problem}`
  return problem.startsWith('no answer') ? problem : `no answer: ${problem}`
}

function listed(values: readonly string[]): string {
  const more = values.length - SHOWN_VALUES
  const shown = values.slice(0, SHOWN_VALUES).join(', ')
  return more > 0 ? `${shown} and ${String(more)} more` : shown
}

const pointAt = (device: Device | undefined, isThere: (place: Place) => boolean) =>
  device?.points.find(({ place }) => isThere(place))

/** What a register says of its point, or the number in it when no point is there. */
function valueIn(
  register: number,
  device: Device | undefined,
  table: Table,
  address: number,
): string {
  const point = pointAt(
    device,
    (it) => it.type === 'register' && it.table === table && it.address === address,
  )
  if (!point) return String(register)
  if (!point.range) return formatValue(register !== 0)
  // A register has 16 bits with a sign.
  const signed = register > 0x7fff ? register - 0x10000 : register
  return formatValue(signed * point.range.step, point.range)
}

function presentValue(
  { object_type, instance, value }: ObjectValue,
  device: Device | undefined,
): string {
  const point = pointAt(
    device,
    (it) => it.type === 'object' && it.object_type === object_type && it.instance === instance,
  )
  return formatValue(value, point?.range)
}

function nodeValue({ node_id, value }: NodeValue, device: Device | undefined): string {
  const point = pointAt(device, (it) => it.type === 'node' && it.node_id === node_id)
  return formatValue(value, point?.range)
}

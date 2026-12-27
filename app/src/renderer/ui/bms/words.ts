import type {
  Certificate,
  Device,
  Period,
  Point,
  PointId,
  PointState,
  Project,
  Protocol,
  Quality,
  Range,
  RoomsMode,
  TimeZone,
  Value,
} from '../../../shared/bms-api'
import { formatNumber } from '../format'
import type { Known, Status } from './feed'

/** A coloured mark with a word beside it. */
export interface Mark {
  readonly colour: 'good' | 'bad' | 'idle'
  readonly text: string
}

/** One line of the overview. */
export interface Row {
  readonly name: string
  readonly reads: string
  /** What the BMS wants it to be. Empty when it does not decide that. */
  readonly asksFor: string
  /** What differs from that in the device, or why the device refused it. */
  readonly note: string
  readonly mark: Mark
}

/** The points that say most about a device, by name, each with the one that asks for it. */
const HEADLINES: readonly { point: string; setpoint?: string }[] = [
  { point: 'supply-air', setpoint: 'supply-air-setpoint' },
  { point: 'building-supply', setpoint: 'supply-setpoint' },
  { point: 'cold-water-out', setpoint: 'cold-water-setpoint' },
  { point: 'room-temperature', setpoint: 'setpoint' },
  { point: 'goods' },
  { point: 'frozen-pressure', setpoint: 'frozen-setpoint' },
  { point: 'air-flow' },
  { point: 'outdoor-air' },
  { point: 'outdoor-temperature' },
  { point: 'running', setpoint: 'auto' },
]

export const PROTOCOLS: Record<Protocol, string> = {
  'modbus-tcp': 'Modbus TCP',
  'bacnet-ip': 'BACnet/IP',
  'opc-ua': 'OPC UA',
}

/**
 * For example `127.0.0.1:5021`, `127.0.0.1:5022 unit 3` behind a gateway, or `device 1004` where the
 * number says which it is.
 */
export function inNetwork({ address, device_number: number, unit_number: unit }: Device): string {
  if (number !== undefined) return `device ${String(number)}`
  return unit === undefined ? address : `${address} unit ${String(unit)}`
}

/** What a person compares with the certificate on the device itself. */
export function certificateInWords({
  name,
  fingerprint,
  valid_from_ms: from,
  valid_until_ms: until,
}: Certificate): readonly { readonly name: string; readonly value: string }[] {
  // For example "22 Dec 2046".
  const day = (time: number) => new Date(time).toUTCString().slice(5, 16)
  return [
    { name: 'For', value: name },
    { name: 'Valid', value: `${day(from)} to ${day(until)}` },
    { name: 'SHA-256', value: fingerprint.replace(/.{4}(?=.)/g, '$& ') },
  ]
}

export const PERIODS: Record<Period, string> = {
  open: 'Open now',
  closed: 'Closed now, and the unit is stopped',
  'warm-up': 'Closed now, but the unit runs to be ready in time',
}

export const ROOMS_MODES: Record<RoomsMode, string> = {
  day: 'The rooms have their setpoints of the day.',
  night: 'The rooms may cool for the night.',
  'warm-up': 'The rooms are heated to be warm in time.',
}

export const NOTHING = '–'

/** `ahu-1` is AHU-1, and `room-unit-1` is Room unit 1. A short word before the number is an abbreviation. */
export function nameOf(device: string): string {
  const [first = '', ...rest] = device.split('-')
  if (first.length <= 3 && rest.length <= 1) return [first.toUpperCase(), ...rest].join('-')
  return [first.charAt(0).toUpperCase() + first.slice(1), ...rest].join(' ')
}

/** For example "AHU-1 supply air". */
export function pointName(id: PointId): string {
  const [device = '', point = ''] = id.split('/')
  return `${nameOf(device)} ${point.replaceAll('-', ' ').replace(/\bco2\b/, 'CO₂')}`
}

export function findPoint(project: Project, id: PointId): Point | undefined {
  return project.devices.flatMap(({ points }) => points).find((point) => point.id === id)
}

/** With as many decimals as the device can tell, and the unit. */
export function formatValue(value: Value | undefined, range?: Range): string {
  if (value === undefined) return NOTHING
  if (typeof value === 'boolean') return value ? 'On' : 'Off'
  const decimals = Math.max(0, Math.ceil(-Math.log10(range?.step ?? 1)))
  return [formatNumber(value, decimals), range?.unit].filter(Boolean).join(' ')
}

/** What the BMS wants a point to be. Without a wish of its own, that is what the device has. */
export const wanted = (state: PointState | undefined): Value | undefined =>
  state?.asked_for ?? state?.value

/**
 * The main values of all devices, and what the BMS asks for. The rooms that it holds are left out,
 * because they have tiles of their own.
 */
export function overviewRows({ project, points, control }: Known, status: Status): Row[] {
  const inTiles = new Set(control?.rooms?.rooms.map(({ temperature }) => temperature))
  return project.devices.flatMap(({ id: device, points: list }) =>
    HEADLINES.flatMap(({ point, setpoint }): Row[] => {
      const read = list.find(({ id }) => id === `${device}/${point}`)
      if (!read || inTiles.has(read.id)) return []
      const state = points[read.id]
      const asked = list.find(({ id }) => setpoint && id === `${device}/${setpoint}`)
      return [
        {
          name: pointName(read.id),
          reads: formatValue(state?.value, read.range),
          asksFor: asked ? formatValue(wanted(points[asked.id]), asked.range) : '',
          note: asked ? differenceOf(points[asked.id], asked.range) : '',
          mark: contactMark(state?.contact, status, 'overview'),
        },
      ]
    }),
  )
}

/** Why a setpoint in the device is not what the BMS wants. Empty when it is. */
export function differenceOf(state: PointState | undefined, range?: Range): string {
  if (!state || state.asked_for === undefined) return ''
  if (state.refusal) return `Refused: ${state.refusal}`
  const wish = formatValue(state.asked_for, range)
  const real = formatValue(state.value, range)
  return state.value === undefined || wish === real ? '' : `The device has ${real}`
}

/** The value that says most about a device. */
export function headline({ project, points }: Known, device: string): string {
  const list = project.devices.find(({ id }) => id === device)?.points ?? []
  const names = HEADLINES.map(({ point }) => `${device}/${point}`)
  const found = names.flatMap((name) => list.filter(({ id }) => id === name))[0] ?? list[0]
  return found ? formatValue(points[found.id]?.value, found.range) : ''
}

/** What to say about the contact with a device, in the overview or in the list of devices. */
export function contactMark(
  contact: Quality | undefined,
  status: Status,
  place: 'overview' | 'devices',
): Mark {
  const inOverview = place === 'overview'
  if (contact === 'silent') return { colour: 'bad', text: inOverview ? 'No contact' : 'Silent' }
  if (status !== 'running') {
    return { colour: 'idle', text: inOverview ? 'Last known' : 'Not asked' }
  }
  if (contact === 'online') return { colour: 'good', text: 'Online' }
  return { colour: 'idle', text: 'Not read yet' }
}

/** Seconds since 1970 as a clock on the wall of the building shows them. */
export function onTheWall(time: number, zone: TimeZone): number {
  const offset = zone === 'computer' ? new Date(time).getTimezoneOffset() * 60 : 0
  return time / 1000 - offset
}

/** For example "Mon 12 Jan, 08:41". */
export function formatMoment(time: number, zone: TimeZone): string {
  const text = new Date(onTheWall(time, zone) * 1000).toUTCString()
  const [weekday = '', day = '', month = '', , clock = ''] = text.split(/,? /)
  return `${weekday} ${String(Number(day))} ${month}, ${clock.slice(0, 5)}`
}

/** For example "08:41:05". */
export const formatClock = (time: number, zone: TimeZone): string =>
  new Date(onTheWall(time, zone) * 1000).toISOString().slice(11, 19)

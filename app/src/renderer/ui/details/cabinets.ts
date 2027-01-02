import type { Equipment } from '../../../shared/api'
import {
  caseOf,
  type CabinetState,
  formOf,
  hasDoors,
  isCabinet,
  isDefrosting,
  keepsGoods,
  limitNow,
  limitsOf,
  type GoodsLimits,
  stateOfCabinet,
} from '../../equipment/cold-goods'
import { coolingPower } from '../../equipment/cooling'
import { type EquipmentType, typeIn } from '../../equipment/type'
import type { Building } from '../../state/building'
import type { Sample } from '../../state/history'
import { formatNumber, formatPower, formatTemperature } from '../format'
import type { Action, Control, Slider, Switch } from './controls'
import type { Fact } from './equipment'
import {
  coolingHint,
  defrostHint,
  doorsFittedHint,
  doorsHeldHint,
  nightBlindHint,
  setpointHint,
} from './hints'
import type { Live, Step } from './how'
import { type Point, pointsOf } from './points'
import type { Status } from './status'
import type { Trend } from './trends'
import { codeOf, formatValue } from './words'

/** What the app knows of a cabinet now, or of a cooler that keeps the goods in its room cold. */
export interface Cabinet {
  readonly equipment: Equipment
  readonly type: EquipmentType
  readonly limits: GoodsLimits | undefined
  readonly points: readonly Point[]
  readonly isOn: boolean
  /** The status `defrost`. */
  readonly defrost: number
  /** What is true, in °C. */
  readonly air: number | undefined
  readonly goods: number | undefined
  readonly coil: number | undefined
  /** How far its valve is open, in percent. */
  readonly valve: number
  /** What its coil takes up, in kW. */
  readonly cooling: number
  readonly state: CabinetState
  /** How many K the goods are below what they may be. Below zero, they are too warm. */
  readonly left: number | undefined
}

/** `undefined` for all equipment that keeps no goods cold. */
export function cabinetOf(building: Building, id: string): Cabinet | undefined {
  const { model } = building
  const equipment = model.equipment.find((it) => it.id === id)
  const type = equipment && typeIn(model, equipment.type)
  if (!equipment || !type || !keepsGoods(type)) return undefined
  const points = pointsOf(building, id)
  const values = (name: string) => points.find((it) => it.name === name)?.values
  const numberOf = (name: string): number | undefined => {
    const it = values(name)
    const value = it?.true_value ?? it?.measured
    return typeof value === 'number' ? value : undefined
  }
  const limits = limitsOf(model, equipment)
  const isOn = (values('on') ?? values('auto'))?.commanded !== false
  const defrost = numberOf('defrost') ?? 1
  const goods = numberOf('goods')
  const hasPower = !building.withoutPower.has(id)
  return {
    equipment,
    type,
    limits,
    points,
    isOn,
    defrost,
    goods,
    air: numberOf(airOf(type)),
    coil: numberOf('coil'),
    valve: numberOf('expansion-valve') ?? 0,
    cooling: Math.max(0, coolingPower(building, id) ?? 0),
    state: stateOfCabinet({ hasPower, isOn, defrost, goods }, limits),
    left: goods !== undefined && limits ? limitNow(limits, defrost) - goods : undefined,
  }
}

/** The sensor in its air: that in a cabinet, or that in the room of a cooler. */
const airOf = (type: EquipmentType): string =>
  type.sensors.find(({ measures }) => {
    if (measures === 'room-temperature') return true
    const inside = caseOf(type)?.paths['air']?.to
    return typeof measures === 'object' && measures['temperature']?.place === (inside ?? '')
  })?.id ?? 'air'

/** With a valve this far open, in percent, a coil that gets refrigerant takes up more than so many kW. */
const [ASKS, GETS] = [60, 0.03]

/** One word on how a cabinet is. What stops all equipment, such as no power, is not for here. */
export function cabinetStatus(building: Building, id: string): Status | undefined {
  const cabinet = cabinetOf(building, id)
  // A cooler with a controller of an earlier kind tells less, and has its own words for that.
  if (!cabinet?.points.some(({ name }) => name === 'defrost')) return undefined
  const { state, valve, cooling, points } = cabinet
  if (state !== 'cooling') return STATES[state]
  const byHand = points.some(({ values }) => values.decider === 'hand') ? ', by hand' : ''
  if (valve > ASKS && cooling < GETS) return { light: 'warn', text: 'No cooling from the plant' }
  return { light: 'good', text: `Cooling${byHand}` }
}

/** So far back the rate at which the goods warm up is looked at, and at least, in seconds. */
const [LOOKS_BACK, NEEDS] = [1800, 300]
/** Slower than this, in K an hour, goods do not get warmer that anyone would notice. */
const SLOW = 0.03
const TWO_DAYS = 48

/**
 * How many hours it takes until the goods are at their limit if they go on as in the last half an hour.
 * `null` when they do not get warmer, and `undefined` when it is too early to tell. It is 0 above the limit.
 */
export function hoursLeft(samples: readonly Sample[], limit: number): number | null | undefined {
  const last = samples.at(-1)
  if (!last) return undefined
  if (last.value > limit) return 0
  const first = samples.find(({ seconds }) => seconds >= last.seconds - LOOKS_BACK)
  const passed = last.seconds - (first?.seconds ?? last.seconds)
  if (!first || passed < NEEDS) return undefined
  const rate = ((last.value - first.value) / passed) * 3600
  return rate < SLOW ? null : (limit - last.value) / rate
}

/** The time until the limit in words. */
export function timeLeftInWords(hours: number | null | undefined): string {
  if (hours === undefined) return 'Known after 5 minutes'
  if (hours === null) return 'They do not get warmer'
  if (hours === 0) return 'They are above it'
  if (hours > TWO_DAYS) return 'More than 2 days'
  const minutes = Math.round(hours * 60)
  if (minutes < 60) return `${String(Math.max(1, minutes))} min at this rate`
  return `${String(Math.floor(minutes / 60))} h ${String(minutes % 60)} min at this rate`
}

/** What a cabinet does that matters most, and the time left. `samples` are those of its goods. */
export function cabinetFacts(
  building: Building,
  id: string,
  samples: readonly Sample[],
): Fact[] | undefined {
  const cabinet = cabinetOf(building, id)
  if (!cabinet || cabinet.goods === undefined) return undefined
  const { goods, limits, defrost, cooling, coil, type, points } = cabinet
  const measured = points.find(({ name }) => name === 'goods')?.values.measured
  const ice = iceOf(building, id, type)
  const limit = limits && limitNow(limits, defrost)
  return [
    {
      id: `${id}/goods`,
      name: 'Goods',
      value:
        formatTemperature(goods) +
        (typeof measured === 'number' ? `, measured ${formatTemperature(measured)}` : ''),
    },
    ...(limit === undefined
      ? []
      : [
          { id: 'limit', name: 'Goods may be', value: `at most ${formatTemperature(limit)}` },
          {
            id: 'left',
            name: 'Time until then',
            value: timeLeftInWords(hoursLeft(samples, limit)),
          },
        ]),
    { id: 'cooling', name: 'Cooling', value: formatPower(cooling) },
    ...(coil === undefined
      ? []
      : [{ id: `${id}/coil`, name: 'Coil', value: formatTemperature(coil) }]),
    ...(ice
      ? [
          {
            id: 'frost',
            name: 'Ice on the coil',
            value: `${formatNumber(ice.filled * 100, 1)} %, ${formatNumber(ice.mass, 2)} kg`,
          },
        ]
      : []),
  ]
}

const iceOf = ({ frost }: Building, id: string, { body }: EquipmentType) => {
  const coil = body.find(({ type }) => type === 'air-evaporator')
  return frost?.[`${id}/${coil?.id ?? ''}`]
}

/** The chart of a cabinet: what matters is how the goods follow the air. */
export function cabinetTrend(building: Building, id: string): Trend | undefined {
  const cabinet = cabinetOf(building, id)
  const point = (name: string) => cabinet?.points.find((it) => it.name === name)?.id
  const [goods, air] = [point('goods'), cabinet && point(airOf(cabinet.type))]
  if (goods === undefined || air === undefined) return undefined
  return {
    title: 'Air and goods',
    unit: '°C',
    decimals: 1,
    lines: [
      { name: 'Goods', point: goods, version: 'true_value' },
      { name: 'Air', point: air, version: 'true_value' },
    ],
  }
}

/** The setpoints of the air that a cabinet for chilled goods can be given, and one for frozen goods. */
const SETPOINTS = { chilled: [-2, 10], frozen: [-26, -14] } as const

/** What can be changed on a cabinet, the most important first. `undefined` for other equipment. */
export function cabinetControls(building: Building, id: string): Control[] | undefined {
  const cabinet = cabinetOf(building, id)
  if (!cabinet?.points.some(({ name }) => name === 'start-defrost')) return undefined
  const { points, type, equipment, isOn, limits, defrost } = cabinet
  const find = (name: string) => points.find((it) => it.name === name)
  const lids = areLids(type)
  return [
    ...written(find('on'), 'Cooling on', (on) =>
      coolingHint(on, isCabinet(type) ? 'cabinet' : 'room'),
    ),
    ...doorsFitted(type, equipment, lids),
    ...(hasDoors(type, equipment) ? heldOpen(find('doors-held-open'), lids) : []),
    ...written(find('lights-on'), 'Lights on', (on) =>
      nightBlindHint(
        on,
        type.body.some((it) => it.type === 'night-blind') && !hasDoors(type, equipment),
      ),
    ),
    ...setpoint(find('air-setpoint'), (limits?.atMost ?? 0) < 0),
    ...defrostNow(find('start-defrost'), isOn && !isDefrosting(defrost)),
  ]
}

/** Whether what closes it lies on top. */
const areLids = ({ look }: EquipmentType): boolean => formOf(look.size.height_m) === 'island'

function written(
  point: Point | undefined,
  name: string,
  hint: (isOn: boolean) => ReturnType<typeof coolingHint>,
): Switch[] {
  if (!point) return []
  return [
    {
      kind: 'switch',
      id: point.id,
      name,
      isOn: point.values.commanded === true,
      command: (value) => ({ type: 'write', point: point.id, value }),
      hint,
      points: [point.id],
    },
  ]
}

/** Only for a cabinet that exists with doors and without. */
function doorsFitted(type: EquipmentType, equipment: Equipment, lids: boolean): Switch[] {
  const size = caseOf(type)?.sizes['front']?.size
  if (size === undefined) return []
  return [
    {
      kind: 'switch',
      id: size,
      name: lids ? 'Lids on' : 'Doors fitted',
      isOn: hasDoors(type, equipment),
      command: (isOn) => ({
        type: 'resize',
        equipment: equipment.id,
        sizes: { [size]: isOn ? 1 : 2 },
      }),
      hint: doorsFittedHint,
    },
  ]
}

function heldOpen(point: Point | undefined, lids: boolean): Switch[] {
  if (!point) return []
  const what = lids ? 'Lids' : 'Doors'
  return [
    {
      kind: 'switch',
      id: point.id,
      name: `${what} held open`,
      isOn: point.values.true_value === true,
      command: (value) => ({ type: 'change-physically', point: point.id, value }),
      hint: (isOpen) => doorsHeldHint(isOpen, what.toLowerCase()),
      points: [point.id],
    },
  ]
}

function setpoint(point: Point | undefined, isFrozen: boolean): Slider[] {
  const value = point?.values.commanded
  const range = point?.range
  if (!point || !range || typeof value !== 'number') return []
  const [min, max] = isFrozen ? SETPOINTS.frozen : SETPOINTS.chilled
  return [
    {
      kind: 'slider',
      id: point.id,
      name: 'Air setpoint',
      value,
      // Another program may have asked for more than people usually do.
      min: Math.max(range.min, Math.min(min, value)),
      max: Math.min(range.max, Math.max(max, value)),
      step: 0.5,
      format: (it) => formatValue(it, range),
      command: (it) => ({ type: 'write', point: point.id, value: it }),
      hint: () => setpointHint('air'),
    },
  ]
}

function defrostNow(point: Point | undefined, canStart: boolean): Action[] {
  if (!point || !canStart) return []
  return [
    {
      kind: 'action',
      id: point.id,
      name: 'Defrost now',
      command: () => ({ type: 'write', point: point.id, value: true }),
      hint: defrostHint,
      points: [point.id],
    },
  ]
}

/** The three things to know about a cabinet, and one about a cooler. From the 3D design. */
export function cabinetSteps(building: Building, id: string): Step[] | undefined {
  const cabinet = cabinetOf(building, id)
  if (!cabinet) return undefined
  const { type, equipment, air, goods, coil, valve, cooling, defrost, limits, isOn } = cabinet
  const degrees = (value: number | undefined) => formatTemperature(value ?? 0)
  const kind = refrigerantOf(building, id)
  const melts = isDefrosting(defrost)
  const live = (name: string, value: string): Live => ({ id: `${id}/${name}`, name, value })
  const power = formatPower(cooling)
  if (!isCabinet(type)) {
    const room = building.model.rooms.find((it) => it.id === equipment.room)?.name.toLowerCase()
    return [
      {
        id: 'cooler',
        title: `Cold ${kind} boils in the coil`,
        text: melts
          ? 'Defrosting: the coil is warmed for some minutes to melt the ice on it.'
          : !isOn
            ? 'It is off. No cold air comes into the room, and the goods in it warm up slowly.'
            : `Fans blow room air across a coil at ${degrees(coil)}. It removes ${power} and keeps the ${room ?? 'room'} at ${degrees(air)}.`,
        live: [live('Goods', degrees(goods))],
      },
    ]
  }
  const keptIn = !hasDoors(type, equipment)
    ? 'Without doors, much of it spills into the aisle.'
    : areLids(type)
      ? 'It is heavy and stays in the tub, and the lids keep the warm air out.'
      : formOf(type.look.size.height_m) === 'counter'
        ? 'The curved glass keeps it in.'
        : 'Closed doors keep it in the cabinet.'
  const spill = building.cases?.[`${id}/${caseOf(type)?.id ?? ''}`]?.spill
  const limit = limits && limitNow(limits, defrost)
  return [
    {
      id: 'air-curtain',
      title: 'A curtain of cold air',
      text: melts
        ? 'Defrosting. The valve is shut for some minutes while ice melts off the coil.'
        : `Fans blow air at ${degrees(air)} down over the goods and take it back at the bottom. ${keptIn}`,
      live: spill === undefined ? [] : [live('Spills out', `${formatNumber(spill, 1)} l/s`)],
    },
    {
      id: 'slow-goods',
      title: 'The goods warm up slowly',
      text:
        `They are at ${degrees(goods)}` +
        (limit === undefined ? '. ' : ` and may not pass ${degrees(limit)}. `) +
        'Turn off the refrigeration and they give you a few hours.',
      live: [],
    },
    {
      id: 'coil',
      title: 'The coil takes the heat away',
      text:
        valve < 1
          ? `Liquid ${kind} boils in the coil when the valve opens. Now it is shut, and the coil is at ${degrees(coil)}.`
          : `Liquid ${kind} boils in the coil at ${degrees(coil)}. The valve is ${formatNumber(valve)} % open and removes ${power}.`,
      live: [],
    },
  ]
}

/** The name of the refrigerant that passes this equipment, as it is used in a sentence. */
function refrigerantOf({ refrigerant_circuits: circuits = [] }: Building, id: string): string {
  const circuit = circuits.find(({ flows }) =>
    flows.some(({ through }) => through.type === 'part' && through.equipment === id),
  )
  if (!circuit) return 'refrigerant'
  return circuit.designation === 'R744' ? 'CO₂' : circuit.refrigerant.toLowerCase()
}

/** One line of the list of all cabinets. */
export interface Listed {
  readonly id: string
  readonly code: string
  readonly name: string
  readonly light: Status['light']
  /** The temperature of the goods. */
  readonly goods: string
  /** How far that is from the limit. */
  readonly note: string
  /** What it does, in a word or two. */
  readonly state: string
  readonly isTooWarm: boolean
}

/** All that keeps goods cold, sorted by how near the goods are to what they may be. */
export function cabinetsInWords(building: Building): Listed[] {
  return building.model.equipment
    .flatMap(({ id }) => cabinetOf(building, id) ?? [])
    .filter(({ goods }) => goods !== undefined)
    .sort((a, b) => (a.left ?? Infinity) - (b.left ?? Infinity))
    .map(({ equipment: { id, name }, goods, left, state }) => ({
      id,
      code: codeOf(id),
      name,
      light: STATES[state].light,
      state: STATES[state].text,
      goods: formatTemperature(goods ?? 0),
      note:
        left === undefined
          ? ''
          : left < 0
            ? `${formatNumber(-left, 1)} K too warm`
            : `${formatNumber(left, 1)} K left`,
      isTooWarm: left !== undefined && left < 0,
    }))
}

const STATES: Readonly<Record<CabinetState, Status>> = {
  'no-power': { light: 'bad', text: 'No power' },
  off: { light: 'warn', text: 'Off' },
  'off-too-warm': { light: 'bad', text: 'Off, goods too warm' },
  'too-warm': { light: 'bad', text: 'Goods too warm' },
  defrosting: { light: 'idle', text: 'Defrosting' },
  cooling: { light: 'good', text: 'Cooling' },
}

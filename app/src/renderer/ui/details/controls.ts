import type {
  Command,
  Equipment,
  Model,
  PointId,
  Range,
  Value,
  WeatherYear,
} from '../../../shared/api'
import {
  behindBreaker,
  type Breaker,
  breakersIn,
  breakerState,
  fedDirectly,
  hasVoltage,
  isLighting,
  isSockets,
} from '../../equipment/electricity'
import { litresIn, tapWaterOf } from '../../equipment/tap-water'
import { type EquipmentType, isGasCooler, typeIn, typeOf } from '../../equipment/type'
import { cyclesOf } from '../../flows/cycle'
import { boilsAt } from '../../flows/saturation'
import type { Building } from '../../state/building'
import { cabinetControls } from './cabinets'
import { moversOf, percentOf, sizeAtStart, sizeGroups } from './groups'
import {
  acknowledgeHint,
  type Behind,
  breakerHint,
  coilSizeHint,
  dayByHandHint,
  fanModeHint,
  fanSizeHint,
  fanSpeedHint,
  heaterSizeHint,
  heatingHint,
  loadHint,
  type Hint,
  outdoorHint,
  peopleHint,
  radiationHint,
  refrigerationHint,
  setpointHint,
  tapHint,
  ventilationHint,
  waterHint,
  weatherHint,
  wheelHint,
} from './hints'
import { type Point, pointsOf, setpointsBySensor } from './points'
import { isSwitch, statusOf } from './status'
import { formatPower, formatTemperature } from '../format'
import { ATMOSPHERE, hasCabinets, isCoolingOthers, plantCooling } from './refrigeration'
import { dayInWords, formatValue, shortList, words } from './words'

interface Common<Asked> {
  /** Stays the same as long as it is the same control. */
  readonly id: string
  readonly name: string
  /** What it asks of the core. */
  readonly command: (asked: Asked) => Command
  /** What to look for afterwards. */
  readonly hint?: (asked: Asked) => Hint
  /** The points that need no other place in the panel, because this shows them. */
  readonly points?: readonly PointId[]
}

export interface Switch extends Common<boolean> {
  readonly kind: 'switch'
  readonly isOn: boolean
  /** A line below the name. */
  readonly note?: string
  /** Gives that line a colour of its own, by what has turned it off. */
  readonly mark?: 'open' | 'tripped'
}

export interface Slider extends Common<number> {
  readonly kind: 'slider'
  readonly value: number
  readonly min: number
  readonly max: number
  readonly step: number
  readonly format: (value: number) => string
}

/** Auto or Hand. `isHand` is what is asked for. */
export interface HandOrAuto extends Common<boolean> {
  readonly kind: 'hand'
  readonly isHand: boolean
  /** What the two are called, if not Auto and Hand. */
  readonly choices?: readonly [auto: string, hand: string]
}

/** A date, such as `2019-07-22`. */
export interface Day extends Common<string> {
  readonly kind: 'day'
  readonly value: string
  readonly first: string
  readonly last: string
  /** A line below the name. */
  readonly note: string
}

export interface Action extends Common<undefined> {
  readonly kind: 'action'
}

export type Control = Switch | Slider | HandOrAuto | Day | Action

/** Hot water from outside the building comes from these parts. */
const HEAT_SOURCES = ['heat-source', 'district-heating']

/** The outdoor temperatures to choose from, in °C. The points of the core allow more. */
const OUTDOORS = { min: -25, max: 35 }
const OUTDOOR: PointId = 'outdoor/temperature'

/** The m² for each person in a full meeting room. */
const AREA_PER_SEAT = 2

/** How much larger or smaller a part can be made, in percent. */
const SIZES: Record<string, { min: number; max: number; hint: (isLarger: boolean) => Hint }> = {
  'Fan size': { min: 50, max: 180, hint: fanSizeHint },
  'Heating coil size': { min: 20, max: 200, hint: coilSizeHint },
}

/** What can be changed on a piece of equipment. It comes from its points and its parts. */
export function equipmentControls(building: Building, id: string): Control[] {
  const points = pointsOf(building, id)
  const equipment = building.model.equipment.find((it) => it.id === id)
  if (!equipment) return []
  const cold = cabinetControls(building, id)
  if (cold) return cold
  const type = typeOf(building.model, id)
  const isPlant = type !== undefined && isCoolingOthers(type)
  const isOfStore = isPlant && hasCabinets(building, id)
  const loads = loadsOf(points, equipment)
  return [
    ...acknowledge(points),
    ...points.filter(isSwitch).map((point) => ({
      ...onOff(
        point,
        points,
        hasRunning(points) ? 'Unit running' : isOfStore ? 'Rack running' : 'Switched on',
      ),
      ...(isOfStore && { hint: refrigerationHint }),
    })),
    ...fanControls(building, id),
    ...(isPlant ? inDegrees(building, id, setpointsOf(points)) : setpointsOf(points)),
    // What the weather does to it is what one wants to try out.
    ...(type && isGasCooler(type)
      ? conditions(building).filter(({ kind }) => kind === 'slider')
      : []),
    ...loads,
    ...setpointOfRoom(building, equipment),
    ...radiationControls(building, equipment),
    // What is asked for a power has no thermostat, and its size changes no heat.
    ...(loads.length > 0 ? [] : powerControls(equipment, typeOf(building.model, equipment.id))),
    ...sizeControls(building, equipment),
    ...wheels(building, id),
    ...handValves(building, equipment),
  ]
}

/**
 * Pressures that a plant holds where its refrigerant boils, each with how cold that is. That is what the
 * pressure is chosen for.
 */
function inDegrees(building: Building, id: string, sliders: readonly Slider[]): Slider[] {
  const sensors = typeOf(building.model, id)?.sensors ?? []
  const points = pointsOf(building, id)
  const held = new Map([...setpointsBySensor(points)].map(([sensor, { id: to }]) => [to, sensor]))
  return sliders.map((slider): Slider => {
    const sensor = sensors.find((it) => `${id}/${it.id}` === held.get(slider.id))
    const measures = typeof sensor?.measures === 'object' ? sensor.measures : {}
    const place = measures['refrigerant-pressure']?.place
    const cycle = cyclesOf(building, id).find((it) => it.id === `${id}/${place ?? ''}`)
    if (place === undefined) return slider
    const finer = { ...slider, step: Math.min(slider.step, 0.5) }
    if (!cycle) return finer
    return {
      ...finer,
      format: (bar) => {
        const celsius = boilsAt(cycle.designation, bar * 100 + ATMOSPHERE)
        const pressure = slider.format(bar)
        return celsius === undefined ? pressure : `${pressure}, ${formatTemperature(celsius)}`
      },
    }
  })
}

/** What can be changed in a room: the temperature that its devices are asked to hold, and people. */
export function roomControls(building: Building, room: string): Control[] {
  const devices = building.model.equipment.filter((it) => it.room === room)
  const all = devices.flatMap(({ id, name: device }) => {
    return roomSetpointsOf(building, id).map((control) => ({ device, control }))
  })
  // A heater has a thermostat of its own beside the room unit.
  const setpoints =
    all.length > 1
      ? all.map(({ device, control }) => ({ ...control, name: `${control.name}, ${device}` }))
      : all.map(({ control }) => control)
  return [...setpoints, ...people(building, room)]
}

/** What a device in a room holds the temperature of it at. */
const roomSetpointsOf = (building: Building, device: string): Slider[] =>
  setpointsOf(
    pointsOf(building, device).filter(({ name }) => /^(room-temperature|setpoint)$/.test(name)),
  )

/**
 * The setpoint that equipment without its own follows: that of the first device in its room that
 * tells its valve how far to open. The core finds it in the same way.
 */
function setpointOfRoom(building: Building, { id, room }: Equipment): Slider[] {
  const actuators = typeOf(building.model, id)?.actuators ?? []
  const followed = actuators.flatMap(({ by }) => by.motor?.follows_room ?? [])
  if (room === undefined || followed.length === 0) return []
  const device = building.model.equipment.find(
    (it) =>
      it.room === room &&
      pointsOf(building, it.id).some(
        ({ kind, name }) => kind === 'status' && followed.includes(name),
      ),
  )
  if (!device) return []
  // A room unit holds a room with a chilled beam between two temperatures.
  if (followed.includes('cooling-valve')) {
    const points = pointsOf(building, device.id)
    const [setpoint, sensor] = ['cooling-setpoint', 'room-temperature'].map((name) =>
      points.find((it) => it.name === name),
    )
    if (!setpoint || !sensor) return []
    return setpointOf(setpoint, sensor).map((it) => ({ ...it, name: 'Room cooled to' }))
  }
  return roomSetpointsOf(building, device.id).map((it) => ({ ...it, name: 'Room setpoint' }))
}

/** How many people work in a room. The core allows more than there are desks for. */
function people(building: Building, id: string): Slider[] {
  const room = building.model.rooms.find((it) => it.id === id)
  const point = pointsOf(building, id).find(({ name }) => name === 'people')
  const value = point?.values.true_value
  if (!room || !point?.range || typeof value !== 'number') return []
  const { range } = point
  const seats = Math.ceil((room.size.width_m * room.size.depth_m) / AREA_PER_SEAT)
  return [
    {
      kind: 'slider',
      id: point.id,
      name: 'People',
      value,
      min: range.min,
      max: Math.min(range.max, Math.max(seats, Math.ceil(value))),
      step: 1,
      format: (it) => formatValue(it, range),
      command: (it) => ({ type: 'change-physically', point: point.id, value: it }),
      hint: (it) => peopleHint(it > value, room.in_use != null),
      points: [point.id],
    },
  ]
}

/** What can be switched off in the whole building. */
export function buildingSwitches(building: Building): Switch[] {
  const { equipment } = building.model
  const heating = equipment
    .filter((it) => isHeatSource(building, it))
    .flatMap((source) => {
      const valves = handValves(building, source)
      const warm = source.settings?.['supply-temperature']
      const open = warm ? `${formatValue(warm.value, celsius)} coming in` : 'Valve open'
      return valves.map((valve) => ({
        ...valve,
        id: `${source.id} ${valve.id}`,
        name: valves.length > 1 ? `${source.name}, ${valve.name}` : source.name,
        note: valve.isOn ? open : 'Valve shut',
      }))
    })
  const units = equipment.flatMap(({ id, name }) => {
    const points = pointsOf(building, id)
    const flow = points.find((it) => it.name === 'air-flow')
    const air = flow?.values.true_value
    return points.filter(isSwitch).map((point) => {
      const control = onOff(point, points, name)
      const type = typeOf(building.model, id)
      if (type && isCoolingOthers(type) && hasCabinets(building, id)) {
        const taken = `${formatPower(plantCooling(building, id))} taken out of the cabinets`
        const note = control.isOn ? taken : statusOf(building, id).text
        return { ...control, note, hint: refrigerationHint }
      }
      const blows = control.isOn && typeof air === 'number' && air >= 1
      return {
        ...control,
        note: blows ? `${formatValue(air, flow?.range)} of air` : statusOf(building, id).text,
      }
    })
  })
  return [...heating, ...waterSwitches(building), ...units]
}

/** The valves that shut the water of the whole building. */
function waterSwitches(building: Building): Switch[] {
  const { fromStreet, supplyValves } = tapWaterOf(building.model)
  const litres = litresIn(building.flows, fromStreet) * 60
  const used = `${formatValue(litres, LITRES)} being used`
  return supplyValves.flatMap(({ equipment, point }) => {
    const found = building.model.equipment.find(({ id }) => id === equipment)
    const valve = found && handValves(building, found).find(({ id }) => id === point)
    if (!valve) return []
    return {
      ...valve,
      name: supplyValves.length > 1 ? `${WATER_SUPPLY}, ${found.name}` : WATER_SUPPLY,
      note: valve.isOn ? used : 'Valve shut',
    }
  })
}

/** The weather: by hand, or real from a day that can be chosen. */
export function conditions(building: Building): Control[] {
  const now = building.points.get(OUTDOOR)?.true_value
  if (typeof now !== 'number') return []
  const { real, by_hand: byHand } = building.weather
  // After a change by hand, the temperature may still be on its way there.
  const value = byHand ?? now
  return [
    ...realWeather(building, now),
    {
      kind: 'slider',
      id: OUTDOOR,
      name: 'Outdoor temperature',
      value,
      min: Math.min(OUTDOORS.min, Math.floor(value)),
      max: Math.max(OUTDOORS.max, Math.ceil(value)),
      step: 1,
      format: (it) => formatValue(it, celsius),
      command: (it) => ({ type: 'change-physically', point: OUTDOOR, value: it }),
      hint: (it) => (real ? weatherHint(true) : outdoorHint(it < value)),
    },
  ]
}

function realWeather({ model, weather }: Building, temperature: number): (HandOrAuto | Day)[] {
  const { real, by_hand: byHand, time } = weather
  const year = yearOf(model.weather_years, real?.year)
  if (!year) return []
  const choice: HandOrAuto = {
    kind: 'hand',
    id: 'weather',
    name: 'Weather',
    choices: ['Real weather', 'By hand'],
    isHand: byHand !== null,
    command: (hand) => {
      // It stays as warm as it is until the slider is moved.
      if (hand) return { type: 'change-physically', point: OUTDOOR, value: tenths(temperature) }
      return real ? { type: 'follow-weather' } : { type: 'use-weather', year: year.id }
    },
    hint: (hand) =>
      hand ? { text: 'The outdoor temperature stays where you set it.' } : weatherHint(false),
  }
  if (!real) return [choice]
  return [
    choice,
    {
      kind: 'day',
      id: 'weather-from',
      name: 'Start date',
      note: `${year.place}, now ${dayInWords(time.slice(0, 10))}`,
      value: real.from,
      first: year.first_day,
      last: year.last_day,
      command: (from) => ({ type: 'use-weather', year: year.id, from }),
      hint: () => (byHand === null ? weatherHint(false) : dayByHandHint()),
    },
  ]
}

const yearOf = (years: readonly WeatherYear[], id: string | undefined): WeatherYear | undefined =>
  years.find((it) => it.id === id) ?? years[0]

/** Who the real weather is from, when the building has any. Its licence asks to show this. */
export function weatherCredit({ model, weather: { real } }: Building): string {
  return real ? (yearOf(model.weather_years, real.year)?.credit ?? '') : ''
}

const tenths = (value: number): number => Math.round(value * 10) / 10

const WATER_SUPPLY = 'Water supply'
const LITRES: Range = { unit: 'l/min', min: 0, max: 100 }
const celsius: Range = { unit: '°C', min: -50, max: 50 }

const isHeatSource = ({ model }: Building, { id, type }: Equipment): boolean =>
  HEAT_SOURCES.includes(type) ||
  (typeOf(model, id)?.body.some((part) => HEAT_SOURCES.includes(part.type)) ?? false)

const hasRunning = (points: readonly Point[]) => points.some(({ name }) => name === 'running')

function onOff({ id, values }: Point, points: readonly Point[], name: string): Switch {
  const movesAir = points.some((it) => it.name === 'air-flow')
  return {
    kind: 'switch',
    id,
    name,
    isOn: values.commanded === true,
    command: (value) => ({ type: 'write', point: id, value }),
    ...(movesAir && { hint: ventilationHint }),
    points: [id],
  }
}

/** Only while the protection holds the unit. It is not a switch: the unit takes it back. */
function acknowledge(points: readonly Point[]): Action[] {
  const button = points.find(({ name }) => name === 'alarm-acknowledge')
  const alarm = points.find(({ name }) => name === 'frost-alarm')
  if (!button || alarm?.values.measured !== true) return []
  return [
    {
      kind: 'action',
      id: button.id,
      name: 'Acknowledge frost protection and restart',
      command: () => ({ type: 'write', point: button.id, value: true }),
      hint: acknowledgeHint,
      points: [button.id],
    },
  ]
}

/** One control for all fans of a unit. One fan alone would push or pull air through the walls. */
function fanControls(building: Building, equipment: string): Control[] {
  const points = moversOf(building, equipment, 'fan')
  const fans = points.flatMap((id) => building.points.get(id) ?? [])
  const [first] = fans
  if (!first || fans.length < points.length) return []
  const isHand = isInHand(building, points)
  const speed = typeof first.commanded === 'number' ? first.commanded : 0
  const mode: HandOrAuto = {
    kind: 'hand',
    id: `${equipment} fan-control`,
    name: 'Fan control',
    isHand,
    // They go on at the speed that they have.
    command: (hand) =>
      hand
        ? { type: 'set-hand-all', points, value: Math.round(speed) }
        : { type: 'set-auto-all', points },
    hint: fanModeHint,
  }
  if (!isHand) return [mode]
  return [
    mode,
    {
      kind: 'slider',
      id: `${equipment} fan-speed`,
      name: 'Fan speed',
      value: speed,
      min: 0,
      max: 100,
      step: 1,
      format: percent,
      command: (value) => ({ type: 'set-hand-all', points, value }),
      hint: fanSpeedHint,
    },
  ]
}

const percent = (value: number): string => `${String(Math.round(value))} %`

/**
 * Whether a person has put them in Hand. While the protection decides, only the activity list still
 * says so.
 */
function isInHand({ points, activity }: Building, actuators: readonly PointId[]): boolean {
  return actuators.every((id) => {
    const decider = points.get(id)?.decider
    if (decider !== 'protection') return decider === 'hand'
    const last = activity.findLast(
      (it) => (it.change === 'hand' || it.change === 'auto') && it.point === id,
    )
    return last?.change === 'hand'
  })
}

/** Each number that is asked for and also measured. */
function setpointsOf(points: readonly Point[]): Slider[] {
  return [...setpointsBySensor(points)].flatMap(([sensorId, setpoint]) => {
    const sensor = points.find((it) => it.id === sensorId)
    return sensor ? setpointOf(setpoint, sensor) : []
  })
}

function setpointOf({ id, name, range, values }: Point, sensor: Point): Slider[] {
  const value = values.commanded
  if (typeof value !== 'number' || !range) return []
  const { min, max } = range
  return [
    {
      kind: 'slider',
      id,
      name: words(name),
      value,
      min,
      max,
      step: stepOf(range),
      format: (it) => formatValue(it, range),
      command: (it) => ({ type: 'write', point: id, value: it }),
      hint: () => setpointHint(sensor.name.replaceAll('-', ' ')),
    },
  ]
}

/** How much power equipment is asked for, such as servers. It cannot use more than it is made for. */
function loadsOf(points: readonly Point[], { sizes }: Equipment): Slider[] {
  const most = sizes?.['power']?.value
  return points.flatMap(({ id, kind, name, range, values }): Slider[] => {
    const value = values.commanded
    if (kind !== 'setpoint' || range?.unit !== 'kW' || typeof value !== 'number') return []
    return [
      {
        kind: 'slider',
        id,
        name: words(name),
        value,
        min: range.min,
        max: typeof most === 'number' ? Math.min(most, range.max) : range.max,
        step: 0.1,
        format: (it) => formatValue(it, range),
        command: (it) => ({ type: 'write', point: id, value: it }),
        hint: (it) => loadHint(it > value),
      },
    ]
  })
}

/** Steps that are easy to hit, and that a person would choose. */
function stepOf({ unit, min, max }: Range): number {
  if (unit === '°C') return 0.5
  const span = max - min
  return span <= 10 ? 0.1 : span <= 200 ? 1 : 10 ** Math.floor(Math.log10(span / 50))
}

function sizeControls(building: Building, { id, sizes = {} }: Equipment): Slider[] {
  return sizeGroups(building, id).flatMap((group): Slider[] => {
    const limits = SIZES[group.name]
    const [first = ''] = group.sizes
    const value = percentOf(building, id, first, sizes[first]?.value)
    if (!limits || value === undefined) return []
    return [
      {
        kind: 'slider',
        id: `${id} ${group.name}`,
        name: group.name,
        value,
        min: Math.min(limits.min, Math.floor(value)),
        max: Math.max(limits.max, Math.ceil(value)),
        step: 5,
        format: percent,
        command: (it) => ({
          type: 'resize',
          equipment: id,
          sizes: Object.fromEntries(
            group.sizes.map((size): [string, Value] => [
              size,
              rounded(((sizeAtStart(building, id, size) ?? 0) * it) / 100),
            ]),
          ),
        }),
        hint: (it) => limits.hint(it > value),
      },
    ]
  })
}

/**
 * The power of an electric heater. It is what is written on it, so this is in kW and not in percent
 * of what it was.
 */
function powerControls({ id, sizes = {} }: Equipment, type: EquipmentType | undefined): Slider[] {
  const heaters = type?.body.filter((part) => part.type === 'electric-heater') ?? []
  return heaters.flatMap((part): Slider[] => {
    const size = part.sizes['power']?.size ?? ''
    const range = type?.sizes.find((it) => it.id === size)?.kind.number
    const value = sizes[size]?.value
    if (!range || typeof value !== 'number') return []
    return [
      {
        kind: 'slider',
        id: `${id} ${size}`,
        name: 'Size',
        value,
        min: range.min,
        max: range.max,
        step: 0.5,
        format: (it) => formatValue(it, range),
        command: (it) => ({ type: 'resize', equipment: id, sizes: { [size]: it } }),
        hint: (it) => heaterSizeHint(it > value),
      },
    ]
  })
}

/** How much of the heat of a warm plate is radiation, where that is a setting. */
function radiationControls({ model }: Building, { id, type: typeId, settings }: Equipment) {
  const type = typeIn(model, typeId)
  const parts = type?.body.filter((part) => part.sizes['radiation']?.setting !== undefined) ?? []
  return parts.flatMap((part): Slider[] => {
    const setting = part.sizes['radiation']?.setting ?? ''
    const kind = type?.settings.find((it) => it.id === setting)?.kind
    const range = typeof kind === 'object' ? kind.number : undefined
    const value = settings?.[setting]?.value
    if (!range || typeof value !== 'number') return []
    return [
      {
        kind: 'slider',
        id: `${id} ${setting}`,
        name: 'Heat by radiation',
        value,
        min: range.min,
        max: range.max,
        step: 1,
        format: (it) => formatValue(it, range),
        command: (it) => ({ type: 'change-setting', equipment: id, setting, value: it }),
        hint: (it) => radiationHint(it > value),
      },
    ]
  })
}

/** So that 286 × 1.4 is not 400.40000000000003. */
const rounded = (value: number): number => Number(value.toPrecision(8))

/** A wheel that stands still is in Hand at 0%. */
function wheels(building: Building, equipment: string): Switch[] {
  const points = moversOf(building, equipment, 'heat-recovery-wheel')
  if (points.length === 0) return []
  const isStopped = isInHand(building, points) && points.every((id) => handOf(building, id) === 0)
  return [
    {
      kind: 'switch',
      id: `${equipment} wheel`,
      name: 'Heat recovery wheel',
      isOn: !isStopped,
      command: (on) =>
        on ? { type: 'set-auto-all', points } : { type: 'set-hand-all', points, value: 0 },
      hint: wheelHint,
    },
  ]
}

/** The value that an actuator was last given in Hand. */
const handOf = ({ activity }: Building, point: PointId): Value | undefined => {
  const last = activity.findLast((it) => it.change === 'hand' && it.point === point)
  return last?.change === 'hand' ? last.new : undefined
}

/** The breakers of a switchboard, the main one first. */
export function breakerSwitches(building: Building, id: string): Switch[] {
  const { model } = building
  const type = typeOf(model, id)
  if (!type) return []
  const breakers = breakersIn(type, id)
  const inOrder = [...breakers.filter((it) => it.isMain), ...breakers.filter((it) => !it.isMain)]
  return inOrder.map((breaker) => breakerSwitch(building, id, breaker))
}

function breakerSwitch(building: Building, equipment: string, breaker: Breaker): Switch {
  const { model, points, electricity, tripped } = building
  const { id, point, isMain } = breaker
  const isOn = points.get(point)?.true_value === true
  const state = breakerState(isOn, tripped.has(point))
  const flow = electricity.get(`${equipment}/${id}`)
  const fed = counted(model, fedDirectly(model, equipment, breaker))
  const group = words(id).replace('Breaker', 'Group')
  const load = {
    closed: !isMain && fed.length === 0 ? 'nothing connected' : formatPower(flow?.power ?? 0),
    open: 'opened by hand',
    tripped: 'tripped by itself',
  }[state]
  return {
    kind: 'switch',
    id: point,
    name: isMain || fed.length === 0 ? (isMain ? 'Main breaker' : group) : shortList(fed),
    note: isMain || fed.length === 0 ? capital(load) : `${group}, ${load}`,
    ...(state !== 'closed' && { mark: state }),
    isOn,
    command: (value) => ({ type: 'change-physically', point, value }),
    hint: (isClosed) =>
      breakerHint(isClosed, whatIsBehind(building, equipment, breaker), hasVoltage(flow)),
    points: [point],
  }
}

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1)

/** The names of devices. Several of one type are counted, for example "3 room units". */
function counted(model: Model, devices: readonly Equipment[]): string[] {
  const types = [...new Set(devices.map(({ type }) => type))]
  return types.flatMap((id) => {
    const [first, ...others] = devices.filter(({ type }) => type === id)
    if (!first) return []
    const name = (typeIn(model, id)?.name ?? words(id)).toLowerCase()
    const many = /(s|x|ch|sh)$/.test(name) ? `${name}es` : `${name}s`
    return others.length === 0 ? [first.name] : [`${String(others.length + 1)} ${many}`]
  })
}

/** What a breaker feeds, for a message about it. */
export function whatIsBehind(building: Building, equipment: string, breaker: Breaker): Behind {
  const { model } = building
  const behind = behindBreaker(model, equipment, breaker)
  const roomsOf = (matches: (type: EquipmentType | undefined) => boolean): string[] => {
    const rooms = behind.filter(({ type }) => matches(typeIn(model, type))).map(({ room }) => room)
    return model.rooms.filter(({ id }) => rooms.includes(id)).map(({ name }) => name)
  }
  const devices = behind.filter(({ type: id }) => {
    const type = typeIn(model, id)
    return !isLighting(type) && !isSockets(type)
  })
  return {
    lit: roomsOf(isLighting),
    sockets: roomsOf(isSockets),
    devices: counted(model, devices),
    isOnNetwork: devices.some(({ id }) =>
      pointsOf(building, id).some(({ kind }) => kind !== 'physical'),
    ),
  }
}

/**
 * Whether a hand valve belongs to something that can be connected to a plant, and is not, such as heat
 * recovery. To open it does nothing then, and to shut the pipe past it would only stop the plant.
 */
function leadsNowhere(model: Model, equipment: string, type: EquipmentType, name: string): boolean {
  const open = type.connections.filter(
    ({ id, required }) =>
      required === false &&
      !model.connections.some(({ from, to }) =>
        [from, to].some((end) => end.id === equipment && end.port === id),
      ),
  )
  return open.some(({ id }) => {
    const family = id.replace(/-(in|out)$/, '')
    return family !== id && name.startsWith(`${family}-`)
  })
}

/** The hand valves of a piece of equipment, and those in the pipes to it. */
function handValves(building: Building, equipment: Equipment): Switch[] {
  const { model } = building
  const tapWater = tapWaterOf(model)
  const supply = new Set(tapWater.supplyValves.map(({ point }) => point))
  const pipes = model.connections.filter(({ medium }) => medium === 'water')
  const joined = (id: string) =>
    pipes.flatMap(({ from, to }) => (from.id === id ? to.id : to.id === id ? from.id : []))
  const feedsHeat = (valve: Equipment) =>
    [valve, ...model.equipment.filter(({ id }) => joined(valve.id).includes(id))].some((it) =>
      isHeatSource(building, it),
    )
  const neighbours = joined(equipment.id)
  /** What the point moves: a part of a kind, that tap water passes or not. */
  const movedBy = (it: Equipment, name: string) => {
    const type = typeOf(model, it.id)
    const part = type?.actuators.find(({ id }) => id === name)?.moves[0]
    return {
      isTap: type?.body.some(({ id, type: kind }) => id === part && kind === 'tap') === true,
      isTapWater: part !== undefined && tapWater.parts.has(`${it.id}/${part}`),
    }
  }
  /** Whether a pipe with tap water, or with other water, goes from here to there. */
  const isJoinedBy = (id: string, isTapWater: boolean) =>
    pipes.some(
      ({ id: pipe, from, to }) =>
        [from.id, to.id].includes(id) &&
        [from.id, to.id].includes(equipment.id) &&
        tapWater.connections.has(pipe) === isTapWater,
    )
  return model.equipment
    .filter(({ id }) => id === equipment.id || neighbours.includes(id))
    .flatMap((it) => {
      const isOwn = it.id === equipment.id
      const type = typeOf(model, it.id)
      const breakers = type ? breakersIn(type, it.id).map(({ point }) => point) : []
      const valves = pointsOf(building, it.id).filter(
        ({ id, name, kind, range }) =>
          kind === 'physical' &&
          !range &&
          !breakers.includes(id) &&
          !(isOwn && type && leadsNowhere(model, it.id, type, name)),
      )
      return valves.flatMap(({ id, name, values }): Switch[] => {
        const { isTap, isTapWater } = movedBy(it, name)
        // A tap belongs to its own place, and a valve to the pipe that it is in.
        if (!isOwn && (isTap || !isJoinedBy(it.id, isTapWater))) return []
        const own = isTap
          ? `${words(name)} held open`
          : name === 'open'
            ? 'Valve open'
            : words(name)
        const usual = isOwn ? own : it.name
        const heating = feedsHeat(it) && !isTapWater ? heatingHint : undefined
        const hint = isTap ? tapHint : supply.has(id) ? waterHint : heating
        return [
          {
            kind: 'switch',
            id,
            name: supply.has(id) ? `${WATER_SUPPLY} open` : usual,
            isOn: values.true_value === true,
            command: (value) => ({ type: 'change-physically', point: id, value }),
            ...(hint && { hint }),
            points: [id],
          },
        ]
      })
    })
}

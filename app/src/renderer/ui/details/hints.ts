import type { ProtocolName } from '../../../shared/api'
import type { SystemId } from '../systems'
import { PROTOCOLS } from './network'
import { listed, shortList } from './words'

/** What to look for after a change, in a sentence or two. */
export interface Hint {
  readonly text: string
  /** Lets the user see it sooner: time goes fast, and this system is shown. */
  readonly watch?: { readonly speed: 60 | 600; readonly system: SystemId }
}

const HOURS = { speed: 600, system: 'temp' } as const

export const heatingHint = (isOpen: boolean): Hint =>
  isOpen
    ? { text: 'Heating is on again. Water warms up first, then the rooms.' }
    : { text: 'Heating is closed. The rooms cool over hours.', watch: HOURS }

export const waterHint = (isOpen: boolean): Hint =>
  isOpen
    ? { text: 'The water is on again. It runs at every tap that is open.' }
    : {
        text: 'The water is shut. Nothing comes from the street, and every tap is dry.',
        watch: { speed: 60, system: 'water' },
      }

export const tapHint = (isOpen: boolean): Hint =>
  isOpen
    ? {
        text: 'It runs until you close it. Watch the water meter.',
        watch: { speed: 60, system: 'water' },
      }
    : { text: 'It is closed. People still use it when they need it.' }

export const ventilationHint = (isOn: boolean): Hint =>
  isOn
    ? { text: 'The unit starts. The dampers open first, then the fans turn.' }
    : { text: 'The unit stops. Without its warm air, the rooms cool slowly.', watch: HOURS }

export const refrigerationHint = (isOn: boolean): Hint =>
  isOn
    ? {
        text: 'The compressors start again, one after the other. The cabinets get cold first, then the food.',
      }
    : {
        text: 'The refrigeration is off. The air in the cabinets warms at once, and the food over hours.',
        watch: { speed: 600, system: 'cool' },
      }

export const wheelHint = (isOn: boolean): Hint =>
  isOn
    ? { text: 'The wheel takes heat from the used air again. The coil needs to add less.' }
    : { text: 'The wheel stops. Watch the heating valve: the coil now has to add all the heat.' }

export const fanModeHint = (isHand: boolean): Hint =>
  isHand
    ? { text: 'The fans are in Hand. Nothing on the network can change their speed now.' }
    : { text: 'The fans are back in Auto, and follow their controller.' }

export const fanSpeedHint = (): Hint => ({
  text: 'The fans take up to a minute to get there. Watch the air flow.',
})

export const setpointHint = (sensor: string): Hint => ({
  text: `Watch the ${sensor} move towards it. Others on the network can change this setpoint again.`,
})

export const fanSizeHint = (isLarger: boolean): Hint => ({
  text: `A ${isLarger ? 'larger' : 'smaller'} fan moves ${isLarger ? 'more' : 'less'} air at the same speed. Watch the air flow.`,
})

export const coilSizeHint = (isLarger: boolean): Hint => ({
  text: `A ${isLarger ? 'larger' : 'smaller'} coil gives ${isLarger ? 'more' : 'less'} heat from the same water. Watch the heating valve.`,
})

export const heaterSizeHint = (isLarger: boolean): Hint => ({
  text: `A ${isLarger ? 'larger' : 'smaller'} heater warms the room ${isLarger ? 'faster' : 'more slowly'} while its thermostat is on.`,
})

export const loadHint = (isMore: boolean): Hint => ({
  text: `All of the electricity becomes heat, so it warms its room ${isMore ? 'more' : 'less'} from now on.`,
})

export const radiationHint = (isMore: boolean): Hint => ({
  text: isMore
    ? 'More of the heat goes straight to the floor, people and goods, and less to the air.'
    : 'More of the heat goes to the air under the ceiling, and less straight to the floor.',
})

export const outdoorHint = (isColder: boolean): Hint => ({
  text: `It is ${isColder ? 'colder' : 'milder'} outdoors. The building now needs ${isColder ? 'more' : 'less'} heat.`,
})

/** `hasHours` is for a room that is empty outside the hours in which it is used. */
export const peopleHint = (isMore: boolean, hasHours: boolean): Hint => ({
  text:
    (isMore
      ? 'More people give more heat and more CO₂. Watch both rise in the room.'
      : 'Fewer people give less heat and less CO₂. Watch both fall in the room.') +
    (hasHours ? ' They are there only in the hours when the room is used.' : ''),
  watch: HOURS,
})

/** With real weather, the temperature takes its time after every change. */
export const weatherHint = (isByHand: boolean): Hint => ({
  text: `The outdoor temperature moves ${isByHand ? 'to what you set' : 'to the real weather'} in ten minutes.`,
  watch: { speed: 60, system: 'temp' },
})

/** Another start date changes only the rest of the weather while the temperature is set by hand. */
export const dayByHandHint = (): Hint => ({
  text: 'The outdoor temperature stays where you set it. Choose “Real weather” to follow this date.',
})

/** `isForBms` says whether the BMS reads the device over it. */
export const protocolHint = (protocol: ProtocolName, isOn: boolean, isForBms: boolean): Hint => ({
  text: isOn
    ? `It speaks ${PROTOCOLS[protocol]} now. Its address and its points are in this panel.`
    : `Nothing can reach it over ${PROTOCOLS[protocol]} any more.` +
      (isForBms ? ' The BMS uses that, so it loses contact with it.' : ''),
})

/** What gets its electricity through a breaker, by name. */
export interface Behind {
  /** The rooms with lamps, and those with sockets. */
  readonly lit: readonly string[]
  readonly sockets: readonly string[]
  readonly devices: readonly string[]
  /** Whether any of the devices talks to others. */
  readonly isOnNetwork: boolean
}

/** `hasVoltage` says whether there is electricity to let through. */
export function breakerHint(isClosed: boolean, behind: Behind, hasVoltage: boolean): Hint {
  if (isClosed) {
    const text = !hasVoltage
      ? 'The breaker is closed, but no power comes to it.'
      : isEmpty(behind)
        ? 'The breaker is closed. Nothing is connected behind it.'
        : `The breaker is closed. ${shortList(allOf(behind))} ${behindCount(behind) === 1 ? 'has' : 'have'} power again.`
    return { text }
  }
  return { text: `The breaker is open. ${whatStops(behind, hasVoltage)}` }
}

/** For breakers that have opened by themselves at once, with the name of each and what it feeds. */
export function tripHint(trips: readonly { breaker: string; behind: Behind }[]): string {
  // One can be behind another one. Then the first of them says all that stops.
  const [widest] = trips.toSorted((a, b) => behindCount(b.behind) - behindCount(a.behind))
  if (!widest) return ''
  const names = listed(trips.map(({ breaker }) => breaker))
  const [have, them] = trips.length === 1 ? ['has', 'it'] : ['have', 'them']
  return `${names} ${have} tripped: too much current passed ${them}. ${whatStops(widest.behind, true)}`
}

const allOf = ({ lit, sockets, devices }: Behind): string[] => [
  ...new Set([...lit, ...sockets, ...devices]),
]
const behindCount = (behind: Behind): number => allOf(behind).length
const isEmpty = (behind: Behind): boolean => behindCount(behind) === 0

function whatStops(behind: Behind, hadPower: boolean): string {
  const { lit, sockets, devices, isOnNetwork } = behind
  const contact = isOnNetwork ? ', and the BMS loses contact' : ''
  if (isEmpty(behind)) return 'Nothing is connected behind it.'
  if (!hadPower) return 'There was no power behind it already.'
  const one = (names: readonly string[], single: string, many: string) =>
    names.length === 1 && !/^\d/.test(names[0] ?? '') ? single : many
  const stops = [
    lit.length > 0 && `${listed(lit)} ${one(lit, 'goes', 'go')} dark.`,
    devices.length > 0 && `${shortList(devices)} ${one(devices, 'stops', 'stop')}${contact}.`,
    lit.length + devices.length === 0 && `The sockets in ${listed(sockets)} are dead.`,
  ]
  return stops.filter(Boolean).join(' ')
}

/** `where` is what gets warm: a cabinet, or the cold room of a cooler under its ceiling. */
export const coolingHint = (isOn: boolean, where: 'cabinet' | 'room'): Hint =>
  isOn
    ? { text: 'Refrigeration is on again. The air gets cold first, and the goods over hours.' }
    : {
        text: `Refrigeration is off. The air in the ${where} warms at once, the goods over hours.`,
        watch: { speed: 600, system: 'cool' },
      }

export const defrostHint = (): Hint => ({
  text: 'Defrost has started. The air warms for some minutes, the goods hardly at all.',
  watch: { speed: 60, system: 'cool' },
})

export const doorsFittedHint = (isOn: boolean): Hint => ({
  text: isOn
    ? 'Doors on. The cabinet needs much less cooling, and the aisle gets warmer.'
    : 'Doors off. Cold air spills into the aisle.',
  watch: { speed: 60, system: 'cool' },
})

/** `what` is doors or lids. */
export const doorsHeldHint = (isOpen: boolean, what: string): Hint => ({
  text: isOpen
    ? `All ${what} stand open. Cold air falls out, and the moist air of the store leaves mist and frost.`
    : `The ${what} are closed. Customers still open one now and then.`,
  ...(isOpen && { watch: { speed: 60, system: 'cool' } }),
})

/** The night blind of a cabinet without doors comes down when its lights go off. */
export const nightBlindHint = (isOn: boolean, hasBlind: boolean): Hint => ({
  text: isOn
    ? `The lights are on.${hasBlind ? ' The night blind goes up.' : ''} They warm the cabinet a little.`
    : `The lights are off.${hasBlind ? ' The night blind comes down and keeps the cold in.' : ''}`,
})

export const acknowledgeHint = (): Hint => ({
  text: 'Acknowledged. The unit starts again when the water in the coil is warm, so the heating must be open.',
})

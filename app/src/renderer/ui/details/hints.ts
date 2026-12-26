import type { ProtocolName } from '../../../shared/api'
import type { SystemId } from '../systems'
import { PROTOCOLS } from './network'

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

export const acknowledgeHint = (): Hint => ({
  text: 'Acknowledged. The unit starts again when the water in the coil is warm, so the heating must be open.',
})

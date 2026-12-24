import type { SystemId } from '../systems'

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

export const outdoorHint = (isColder: boolean): Hint => ({
  text: `It is ${isColder ? 'colder' : 'milder'} outdoors. The building now needs ${isColder ? 'more' : 'less'} heat.`,
})

export const acknowledgeHint = (): Hint => ({
  text: 'Acknowledged. The unit starts again when the water in the coil is warm, so the heating must be open.',
})

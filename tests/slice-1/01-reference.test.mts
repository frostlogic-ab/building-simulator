import { test } from 'node:test'
import { cargoTest } from './existing.mts'

test('1. With the heating off, the room follows the reference within 0.5 °C for 48 h', (t) =>
  cargoTest(
    t,
    'bsim-core',
    'validation',
    'with_the_heating_off_the_room_stays_within_half_a_degree_for_48_hours',
  ))

import { test } from 'node:test'
import { cargoTest } from './existing.mts'

test('7. A larger fan and a new heater make no other value jump', (t) =>
  cargoTest(
    t,
    'bsim-core',
    'live_changes',
    'a_larger_fan_and_a_new_heater_make_nothing_else_jump',
  ))

import { test } from 'node:test'
import { cargoTest } from './existing.mts'

test('4. With the BMS stopped, the unit continues on its last setpoint', (t) =>
  cargoTest(
    t,
    'bsim-bms',
    'with_core',
    'without_the_bms_the_unit_carries_on_with_its_last_setpoint',
  ))

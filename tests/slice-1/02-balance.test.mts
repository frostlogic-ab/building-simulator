import { test } from 'node:test'
import { cargoTest } from './existing.mts'

test('2. Heat in, out and stored agree within 0.5% over a day', (t) =>
  cargoTest(t, 'bsim-core', 'ahu', 'the_whole_building_keeps_its_energy_balance_over_a_day'))

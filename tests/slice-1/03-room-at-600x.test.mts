import { test } from 'node:test'
import { cargoTest } from './existing.mts'

// Two working days take five minutes.
test('3. The BMS holds the room at 21 ± 0.5 °C in working hours, at 600×', (t) =>
  cargoTest(
    t,
    'bsim-bms',
    'with_core',
    'at_600x_the_room_is_warm_from_sunday_evening_to_tuesday_evening',
  ))

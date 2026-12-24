# The first slice, from end to end

The first slice is one room, one air handling unit and one BMS. Section 12 of the spec ends with ten points under "Done when". Each has a test that uses the real programs, and this page has what those tests measured.

```
node scripts/slice-1.mjs
```

It takes about eleven minutes, because one test runs in real time, and about 25 without a graphics card. [CONTRIBUTING.md](../CONTRIBUTING.md#the-first-slice) says what it needs. GitHub runs it on both systems for every pull request, and shows the table on the page of the run.

## Results

On a computer with a graphics card every point passes. On GitHub's computers, which have none, every point passes too, but on Windows there point 8 only within a wider limit, because it takes longer than one second. Measured on 24 December 2026, on a computer with Windows 11 and a graphics card, and on GitHub's computers in [this run](https://github.com/frostlogic-ab/building-simulator/actions/runs/51634814791). **No Mac on a desk has been measured:** the Apple Silicon numbers are from a virtual Mac at GitHub.

| Done when | Windows 11, with a graphics card | Windows at GitHub | Apple Silicon at GitHub | Test |
|---|---|---|---|---|
| 1. With the heating off, the room follows the reference within 0.5 °C for 48 h | at most 0.26 °C from it, with the heating shut and with the unit stopped | the same | the same | `core/tests/validation.rs`: `with_the_heating_off_the_room_stays_within_half_a_degree_for_48_hours` |
| 2. Heat in, out and stored agree within 0.5% over a day | less than 0.0001% missing | the same | the same | `core/tests/ahu.rs`: `the_whole_building_keeps_its_energy_balance_over_a_day` |
| 3. The BMS holds the room at 21 ± 0.5 °C in working hours, at 1× | 21.03 to 21.04 °C. Setpoints 0.0 °C from those at 600× | the same | the same | `tests/slice-1/03-room-at-1x.test.mts`, `bms/tests/with_core.rs`: `ten_minutes_at_1x_give_the_same_setpoints_as_at_600x` |
| 3. The same, at 600× | 20.86 to 21.06 °C in two working days | the same | the same | `bms/tests/with_core.rs`: `at_600x_the_room_is_warm_from_sunday_evening_to_tuesday_evening` |
| 4. With the BMS stopped, the unit continues on its last setpoint | 25.9 °C still there after 11 h, supply air 25.80 °C | 25.9 °C, supply air 25.81 °C | 25.9 °C, supply air 25.81 °C | `bms/tests/with_core.rs`: `without_the_bms_the_unit_carries_on_with_its_last_setpoint` |
| 5. An unrelated Modbus program reads both devices and writes a setpoint. The 3D view, the panel and the activity list show it with its address | 23 registers read. In the panel after 0.2 s, valve closed in 3D after 65 s, listed as `127.0.0.1:50612` | 1.2 s, 69 s, `127.0.0.1:63684` | 0.1 s, 64 s, `127.0.0.1:49326` | `app/e2e/slice-1/outside-client.spec.ts` |
| 6. Frost protection stops the unit, whatever the network says | stopped after about 6 min, and stayed so for 2.1 h and 100 writes. Coldest water 0.7 °C | the same | the same | `tests/slice-1/06-frost-protection.test.mts` |
| 7. A larger fan and a new heater make no other value jump | room 0.0021 °C (limit 0.0092), 14 values within their limits | the same | the same | `core/tests/live_changes.rs`: `a_larger_fan_and_a_new_heater_make_nothing_else_jump` |
| 8. A change in the app is visible in 3D within one second at 1× | 0.20 to 0.28 s in 6 clicks, at 164 pictures a second | **1.00 to 1.45 s**, at 3 pictures a second. All 6 clicks took longer than 1 s | 0.29 to 0.51 s, at 60 pictures a second | `app/e2e/slice-1/click-to-3d.spec.ts` |
| 9. The same 30 simulated days give identical data twice | 0 of 1,944,045 values differ. With the BMS, the same 992 changes in 2 days | the same | the same | `tests/slice-1/09-same-run-twice.test.mts` |
| 10. It works on Windows and Apple Silicon, and the licence check is clean | Windows 11, licences accepted: all crates, 8 of 8 npm packages, 18 of 18 assets | Windows Server 2025, the same | macOS on arm64, the same | `scripts/check.mjs licences` |

- **1.** The curves are made with the Modelica Buildings Library. The engine gets the same inputs as the reference, so it runs without fan heat and frost protection there. [deviations.md](../validation/deviations.md) has every curve.
- **3 at 1×.** Nobody can wait for a working day in real time. The room is watched for the first ten minutes of Monday's working hours, after a night without heating. Beside that, the BMS must choose the same setpoints at 1× as at 600×, where two whole days are tested.
- **5.** The client is [client.py](../tests/slice-1/client.py), written with `pymodbus`. It gets the address list that the core exports, and nothing else. In 3D the write shows as what it does to the unit: the heating valve closes, which takes a minute as with a real motor.
- **6.** The client switches the unit off and on, asks for full speed and warm air, and acknowledges the alarm, over and over. The unit stays stopped. Once the heating is open again, the same acknowledge starts it.
- **7.** Both changes are made in the same step. The limits are what physics allows in half a second, and `core/tests/live_changes.rs` explains them. `app/e2e/place.spec.ts` checks the heater in the app too.
- **8.** The heating is shut and opened in the panel, six times. The time runs from the click to the picture that shows the valve. Most of it is waiting for the next step of the core, which comes every half second at 1×. With a graphics card the limit is one second. The limit is wider only without one, and only when a picture takes longer than 50 ms before the first click: by the time of four such pictures, and at most two seconds. **GitHub's Windows needs that,** because it draws only a few pictures a second. The Mac there gets one second. Without a graphics card the test may also be tried twice, and the results say so if it was.
- **9.** Compared are the true value of every point and what every sensor reports, once a minute. The BMS is not there for the 30 days, so two days with it are compared as well.

## What it looks like

| | |
|---|---|
| ![The air handling unit in 3D with its panel. The supply air setpoint is 12.0 °C and the heating valve is nearly shut](slice-1/outside-client-3d.jpg) | ![The panel of the building. The first line of the activity list is AHU-1 supply air setpoint, 22.9 to 12.0 °C, from 127.0.0.1:55593](slice-1/outside-client-activity.jpg) |
| **Point 5.** The outside client has asked for 12 °C. The valve closes, and the supply air falls | The activity list has the write, with the address of the client |
| ![The building at night. The heating water is shut and the room is at 12.6 °C](slice-1/heating-closed.jpg) | ![The air handling unit, stopped. Its status is Frost protection, and the water in the coil is at 0.8 °C](slice-1/frost-protection.jpg) |
| 24 hours after the heating was closed | 24 hours after the heating was closed and the wheel was stopped |

## See the switch-off table yourself

Spec section 12 has a table of what happens when you switch things off. It is without the BMS, which would stop the unit at night. For each row:

1. Start the app anew, so that it is Monday 00:00 and −10 °C outdoors. When you close it after a row, choose not to save.
2. Open **BMS** and turn **BMS running** off. Go back to **Building**.
3. In the panel on the right, turn **Air handling unit** on. The BMS had stopped it for the night.
4. Do what the row says. For the wheel, choose **Air handling unit** under **Look at**. Its panel has **Heat recovery wheel**.
5. Choose **600×**. Read the room at 06:00, after 36 seconds, and at 00:00, after two and a half minutes.

| You do | Room at 06:00 | Room at 00:00 | Also seen |
|---|---|---|---|
| Nothing more | 21.6 °C | 21.4 °C | The unit runs |
| Turn **Heating water** off | 14.9 °C | 12.6 °C | The unit runs, and its air turns blue |
| Turn **Air handling unit** off again | 19.2 °C | 17.9 °C | The fans stand still |
| Turn **Heating water** and **Heat recovery wheel** off | 19.1 °C | 17.9 °C | **Frost protection** stops the unit after about five simulated minutes |

These numbers were read in the app on Windows, by a script that pressed the same buttons. They are 0.2 to 0.9 °C above those in [deviations.md](../validation/deviations.md#when-you-switch-things-off), where the building has first run for five days and the walls have settled.

## What turned out different from the spec

- **The room cools faster than the hand calculation at first.** With the heating closed it is at 14.2 °C after 6 hours, not about 17 °C. With the unit stopped it is at 18.3 °C, not about 19.5 °C. After 24 hours both are within 0.2 °C of it. The reference model says the same as the engine: 13.9 and 18.3 °C. The spec leaves the last word to the reference, so the engine was not changed.
- **The unit does not run all day.** The table in the spec has the unit running day and night. The BMS stops it from 19:00, and starts it hours before 07:00 so that the room is warm in time.
- **An outside write stays only until the BMS has a new value,** as section 5 of the spec says. In working hours that can be a minute later. The test of point 5 therefore stops the BMS first, so that the picture shows what the client did and nothing else.
- **A setpoint is not seen in 3D by itself.** The 3D view shows only what truly happens, so the write is visible as the valve that closes. The panel shows the number at once.
- **More points than in the spec.** Later slices have added two to the room unit, its radiator valve and CO₂.
- **Two computers can give different last digits.** The 30 days of point 9 are identical when they run twice on the same computer, as the spec asks. Windows and Apple Silicon do not give the same file.
- **A computer that is too busy runs slower than real time.** On GitHub's Windows, drawing in 3D without a graphics card used every processor, and the building beside it ran at 0.95×. The core does not hurry afterwards, and the app shows the true speed. The script therefore runs the test at 1× by itself there.

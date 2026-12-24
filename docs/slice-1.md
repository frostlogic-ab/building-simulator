# The first slice, from end to end

The first slice is one room, one air handling unit and one BMS. Section 12 of the spec ends with ten points under "Done when". Each has a test that uses the real programs, and this page has what those tests measured.

```
node scripts/slice-1.mjs
```

It takes about eleven minutes, because one test runs in real time. [CONTRIBUTING.md](../CONTRIBUTING.md#the-first-slice) says what it needs. GitHub runs it on both systems for every pull request, and shows the table on the page of the run.

## Results

Every point passes on both systems. Measured on 24 December 2026, on a computer with Windows 11 and a graphics card, and on GitHub's computers in [this run](https://github.com/frostlogic-ab/building-simulator/actions/runs/@@RUN@@). **No Mac on a desk has been measured:** the Apple Silicon numbers are from a virtual Mac at GitHub.

@@TABLE@@

- **1.** The curves are made with the Modelica Buildings Library. The engine gets the same inputs as the reference, so it runs without fan heat and frost protection there. [deviations.md](../validation/deviations.md) has every curve.
- **3 at 1×.** Nobody can wait for a working day in real time. The room is watched for the first ten minutes of Monday's working hours, after a night without heating. Beside that, the BMS must choose the same setpoints at 1× as at 600×, where two whole days are tested.
- **5.** The client is [client.py](../tests/slice-1/client.py), written with `pymodbus`. It gets the address list that the core exports, and nothing else. In 3D the write shows as what it does to the unit: the heating valve closes, which takes a minute as with a real motor.
- **6.** The client switches the unit off and on, asks for full speed and warm air, and acknowledges the alarm, over and over. The unit stays stopped. Once the heating is open again, the same acknowledge starts it.
- **7.** Both changes are made in the same step. The limits are what physics allows in half a second, and `core/tests/live_changes.rs` explains them. `app/e2e/place.spec.ts` checks the heater in the app too.
- **8.** The heating is shut and opened in the panel, six times. The time runs from the click to the picture that shows the valve. Most of it is waiting for the next step of the core, which comes every half second at 1×. With a graphics card the limit is one second. GitHub's computers have none, so there each click may take as long as four of its slowest pictures on top. **On GitHub's Windows that extra time was needed,** because it draws only a few pictures a second.
- **9.** Compared are the true value of every point and what every sensor reports, once a minute. The second line is the building with the BMS, which gives the same run as well.

## What it looks like

| | |
|---|---|
| ![The air handling unit in 3D with its panel. The supply air setpoint is 12.0 °C and the heating valve is nearly shut](slice-1/outside-client-3d.jpg) | ![The panel of the building. The first line of the activity list is AHU-1 supply air setpoint, 22.9 to 12.0 °C, from 127.0.0.1:63986](slice-1/outside-client-activity.jpg) |
| **Point 5.** The outside client has asked for 12 °C. The valve closes, and the supply air falls | The activity list has the write, with the address of the client |
| ![The building at night. The heating water is shut and the room is at 12.6 °C](slice-1/heating-closed.jpg) | ![The air handling unit, stopped. Its status is Frost protection, and the water in the coil is at 1.0 °C](slice-1/frost-protection.jpg) |
| 24 hours after the heating was closed | 24 hours after the heating was closed and the wheel was stopped |

## See the switch-off table yourself

Spec section 12 has a table of what happens when you switch things off. It is without the BMS, which would stop the unit at night. For each row:

1. Start the app anew, so that it is Monday 00:00 and −10 °C outdoors.
2. Open **BMS** and turn **BMS running** off. Go back to **Building**.
3. In the panel on the right, turn **Air handling unit** on. The BMS had stopped it for the night.
4. Do what the row says. The wheel is under **Look at** > **Air handling unit** > **Heat recovery wheel**.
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
@@MAC@@

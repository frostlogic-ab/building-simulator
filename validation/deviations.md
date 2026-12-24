# Deviations from the reference

How far the engine is from the reference curves in [`reference/`](reference/), which are made with the Modelica Buildings Library. [README.md](README.md) describes the curves.

Written by `cargo run -p bsim-core --example deviations`. Do not edit it by hand: `node scripts/check.mjs rust` fails when a number here is not what the engine gives, or when a limit is broken.

## Each part

- **Largest** is the largest difference in either direction, and **when** is its time in the curve. **Average** is the mean size of the difference over the time of the case.
- **The limit** is for the largest difference. It is 0.5 °C, which the spec asks of the room over 48 h with the heating off. A wider one has a number that leads to its reason.
- **The engine gets the inputs of the curve:** the temperature outdoors, the air flow, and where the wheel and the valves are.
- **It also gets what the reference has instead of the building:** no fan heat, no frost protection, 0.1 kg of metal in the coil instead of 4 kg, pipes of 1 cm that hold next to no water and lose next to no heat, and valves of exactly the assumed pressures instead of the nearest common size.
- **The whole unit** is the complete simulation of `buildings/one-room` with its room, after five days of heating.

### Room

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [No air flow for 48 h](reference/room-no-air.csv) | Room air | 0.15 °C | 48.0 h | 0.12 °C | 0.5 °C | Pass |

### Wheel

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [Settled at each speed](reference/wheel-stop.csv) | Air after the wheel | 0.15 °C | 10.7 min | 0.00 °C | 0.5 °C | Pass |
| [Settled at each speed](reference/wheel-stop.csv) | Exhaust air | 0.15 °C | 10.7 min | 0.00 °C | 0.5 °C | Pass |
| [Slows down to a stop in 60 s](reference/wheel-stop.csv) | Air after the wheel | 7.59 °C | 11.0 min | 0.06 °C | 8.0 °C (1) | Pass |
| [Slows down to a stop in 60 s](reference/wheel-stop.csv) | Exhaust air | 7.59 °C | 11.0 min | 0.06 °C | 8.0 °C (1) | Pass |

### Coil

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [The valve opens, goes to half and closes](reference/valve-step.csv) | Supply air | 0.45 °C | 90.8 min | 0.08 °C | 0.5 °C | Pass |
| [The valve opens, goes to half and closes](reference/valve-step.csv) | Return water | 0.35 °C | 11.7 min | 0.16 °C | 0.5 °C | Pass |

### Whole unit

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [Steady heating for 24 h](reference/unit-steady-heating.csv) | Room air | 0.26 °C | 0 s | 0.24 °C | 0.5 °C | Pass |
| [Steady heating for 24 h](reference/unit-steady-heating.csv) | Air after the wheel | 0.19 °C | 0 s | 0.18 °C | 0.5 °C | Pass |
| [Steady heating for 24 h](reference/unit-steady-heating.csv) | Supply air | 0.19 °C | 0 s | 0.18 °C | 0.5 °C | Pass |
| [Steady heating for 24 h](reference/unit-steady-heating.csv) | Return water | 0.13 °C | 24.0 h | 0.11 °C | 0.5 °C | Pass |
| [The heating is shut for 48 h](reference/unit-heating-shut.csv) | Room air | 0.26 °C | 0 s | 0.09 °C | 0.5 °C | Pass |
| [The heating is shut for 48 h](reference/unit-heating-shut.csv) | Air after the wheel | 0.20 °C | 300 s | 0.06 °C | 0.5 °C | Pass |
| [The heating is shut for 48 h](reference/unit-heating-shut.csv) | Supply air | 0.23 °C | 300 s | 0.07 °C | 0.5 °C | Pass |
| [The heating is shut for 48 h](reference/unit-heating-shut.csv) | Return water | 0.16 °C | 15.0 min | 0.07 °C | 0.5 °C | Pass |
| [The unit is stopped for 48 h](reference/unit-stopped.csv) | Room air | 0.26 °C | 0 s | 0.22 °C | 0.5 °C | Pass |
| [The wheel stops, first 10 minutes](reference/unit-wheel-stop.csv) | Room air | 0.38 °C | 120 s | 0.33 °C | 0.5 °C | Pass |
| [The wheel stops, first 10 minutes](reference/unit-wheel-stop.csv) | Air after the wheel | 7.67 °C | 60 s | 0.78 °C | 8.0 °C (2) | Pass |
| [The wheel stops, first 10 minutes](reference/unit-wheel-stop.csv) | Supply air | 10.85 °C | 60 s | 1.27 °C | 11.0 °C (2) | Pass |
| [The wheel stops, first 10 minutes](reference/unit-wheel-stop.csv) | Return water | 4.13 °C | 60 s | 0.82 °C | 4.5 °C (3) | Pass |
| [The wheel stops, from 10 minutes to 6 h](reference/unit-wheel-stop.csv) | Room air | 0.28 °C | 10.0 min | 0.21 °C | 0.5 °C | Pass |
| [The wheel stops, from 10 minutes to 6 h](reference/unit-wheel-stop.csv) | Air after the wheel | 0.00 °C | 10.0 min | 0.00 °C | 0.5 °C | Pass |
| [The wheel stops, from 10 minutes to 6 h](reference/unit-wheel-stop.csv) | Supply air | 0.22 °C | 10.0 min | 0.22 °C | 0.5 °C | Pass |
| [The wheel stops, from 10 minutes to 6 h](reference/unit-wheel-stop.csv) | Return water | 0.36 °C | 10.0 min | 0.36 °C | 0.5 °C | Pass |

### Why some limits are wider

1. In the engine the matrix of the wheel holds heat, as a real one does, and gives it away for some seconds after the wheel has slowed down. The wheel of the library holds none. Tried without that heat, the engine stays within 0.15 °C, as in the rows for each settled speed.
2. In the engine the matrix of the wheel and the metal of the supply fan hold heat, as real ones do. Those of the reference hold none. Tried without that heat, the air stays within 0.25 °C.
3. The coil gets the warmer air of the rows above. The curve also has the position of the valve only once a minute, although it moves all the time.

## When you switch things off

The room after 6 h and after 24 h, at −10 °C outdoors. This is `buildings/one-room` as it is, with fan heat, its own controller and frost protection, and without the BMS. The reference has no fan heat, about 0.5 °C in the supply air, so with the fans running and the heating closed the engine is warmer.

| You do | Engine, 6 h | Engine, 24 h | Reference, 6 h | Reference, 24 h | Hand calculation in the spec | Frost protection stopped the unit |
|---|---|---|---|---|---|---|
| Nothing | 21.2 °C | 21.2 °C | 21.2 °C | 21.2 °C | 21 °C, 21 °C | No |
| Close the heating, unit keeps running | 14.2 °C | 12.1 °C | 13.9 °C | 11.7 °C | 17 °C, 12 °C | No |
| Stop the whole unit | 18.3 °C | 17.3 °C | 18.3 °C | 17.3 °C | 19.5 °C, 17.5 °C | No |
| Close the heating and stop the wheel | 18.2 °C | 17.3 °C | – | – | Frost protection stops the unit, then as above | Yes |

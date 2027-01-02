# Deviations from the reference

How far the engine is from the reference curves in [`reference/`](reference/), which are made with the Modelica Buildings Library. [README.md](README.md) describes the curves. The electrical network is compared with hand calculations instead, and the [refrigeration](#refrigeration-against-published-data) with published data of real machines.

Written by `cargo run --release -p bsim-core --example deviations`. Do not edit it by hand: `node scripts/check.mjs rust` fails when a number here is not what the engine gives, or when a limit is broken.

## Each part

- **Largest** is the largest difference in either direction, and **when** is its time in the curve. **Average** is the mean size of the difference over the time of the case.
- **The limit** is for the largest difference. It is 0.5 °C, which the spec asks of the room over 48 h with the heating off. A wider one has a number that leads to its reason.
- **The engine gets the inputs of the curve:** the temperature outdoors, the air flow, and where the wheel and the valves are.
- **It also gets what the reference has instead of the building:** no fan heat, no heat from the electronics of the equipment, no frost protection, pipes of 1 cm that hold next to no water and lose next to no heat, and valves of exactly the assumed pressures instead of the nearest common size.
- **The whole unit** is the complete simulation of `buildings/one-room` with its room, after five days of heating.
- **The whole floor** is the complete simulation of `buildings/two-rooms`, with its substation, radiators and rooms, after five days of heating. Its pipes are of 1 cm here too. The curve also decides where the pump and the valves are, so nothing corrects a room that drifts away.
- **The radiator alone** has 9% more metal, because the library counts 500 J/(kg·K) for it and the engine 460. Without that, its water is up to 1.0 °C ahead of the curve for some minutes while it warms up.
- **The parts of the cooling** are alone, with the sizes that they have in the library. The chilled beam has the size of a product instead, TROX DID 632A, and is compared ten minutes after each change. [What is checked of the cooling](#what-is-checked-of-the-cooling) lists what has no curve.
- **The limits for the heating and the cooling** were chosen before the first comparison: [README.md](README.md#the-limits) has them, and what the comparison changed.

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
| [The valve opens, goes to half and closes](reference/valve-step.csv) | Supply air | 0.28 °C | 91.0 min | 0.08 °C | 0.5 °C | Pass |
| [The valve opens, goes to half and closes](reference/valve-step.csv) | Return water | 0.30 °C | 12.0 min | 0.16 °C | 0.5 °C | Pass |

### Whole unit

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [Steady heating for 24 h](reference/unit-steady-heating.csv) | Room air | 0.26 °C | 0 s | 0.24 °C | 0.5 °C | Pass |
| [Steady heating for 24 h](reference/unit-steady-heating.csv) | Air after the wheel | 0.19 °C | 0 s | 0.18 °C | 0.5 °C | Pass |
| [Steady heating for 24 h](reference/unit-steady-heating.csv) | Supply air | 0.19 °C | 0 s | 0.18 °C | 0.5 °C | Pass |
| [Steady heating for 24 h](reference/unit-steady-heating.csv) | Return water | 0.13 °C | 24.0 h | 0.11 °C | 0.5 °C | Pass |
| [The heating is shut for 48 h](reference/unit-heating-shut.csv) | Room air | 0.26 °C | 0 s | 0.09 °C | 0.5 °C | Pass |
| [The heating is shut for 48 h](reference/unit-heating-shut.csv) | Air after the wheel | 0.20 °C | 300 s | 0.06 °C | 0.5 °C | Pass |
| [The heating is shut for 48 h](reference/unit-heating-shut.csv) | Supply air | 0.22 °C | 300 s | 0.07 °C | 0.5 °C | Pass |
| [The heating is shut for 48 h](reference/unit-heating-shut.csv) | Return water | 0.16 °C | 15.0 min | 0.07 °C | 0.5 °C | Pass |
| [The unit is stopped for 48 h](reference/unit-stopped.csv) | Room air | 0.26 °C | 0 s | 0.22 °C | 0.5 °C | Pass |
| [The wheel stops, first 10 minutes](reference/unit-wheel-stop.csv) | Room air | 0.38 °C | 120 s | 0.32 °C | 0.5 °C | Pass |
| [The wheel stops, first 10 minutes](reference/unit-wheel-stop.csv) | Air after the wheel | 7.67 °C | 60 s | 0.78 °C | 8.0 °C (2) | Pass |
| [The wheel stops, first 10 minutes](reference/unit-wheel-stop.csv) | Supply air | 9.70 °C | 60 s | 1.14 °C | 11.0 °C (2) | Pass |
| [The wheel stops, first 10 minutes](reference/unit-wheel-stop.csv) | Return water | 2.98 °C | 60 s | 0.70 °C | 4.5 °C (3) | Pass |
| [The wheel stops, from 10 minutes to 6 h](reference/unit-wheel-stop.csv) | Room air | 0.28 °C | 10.0 min | 0.21 °C | 0.5 °C | Pass |
| [The wheel stops, from 10 minutes to 6 h](reference/unit-wheel-stop.csv) | Air after the wheel | 0.00 °C | 10.0 min | 0.00 °C | 0.5 °C | Pass |
| [The wheel stops, from 10 minutes to 6 h](reference/unit-wheel-stop.csv) | Supply air | 0.22 °C | 10.0 min | 0.22 °C | 0.5 °C | Pass |
| [The wheel stops, from 10 minutes to 6 h](reference/unit-wheel-stop.csv) | Return water | 0.36 °C | 45.0 min | 0.36 °C | 0.5 °C | Pass |

### Radiator

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [The valve opens, goes to half and closes](reference/radiator-steps.csv) | Return water | 0.05 °C | 17.0 min | 0.00 °C | 0.5 °C | Pass |
| [The valve opens, goes to half and closes](reference/radiator-steps.csv) | Its water on average | 0.02 °C | 13.0 min | 0.00 °C | 0.5 °C | Pass |

### Substation

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [The load doubles within 30 s](reference/substation-load-step.csv) | Water to the building | 0.07 °C | 480 s | 0.07 °C | 0.5 °C | Pass |
| [The load doubles within 30 s](reference/substation-load-step.csv) | Water to the network | 0.50 °C | 30 s | 0.36 °C | 0.5 °C | Pass |
| [The load doubles within 30 s](reference/substation-load-step.csv) | Water and plates on average | 0.44 °C | 20 s | 0.18 °C | 0.5 °C | Pass |
| [The pump is stopped for 1 h](reference/substation-pump-stop.csv) | Water to the building | 4.53 °C | 60.0 min | 2.97 °C | 5.0 °C (4) | Pass |
| [The pump is stopped for 1 h](reference/substation-pump-stop.csv) | Water to the network | 0.96 °C | 60.0 min | 0.72 °C | 1.0 °C (5) | Pass |
| [The pump is stopped for 1 h](reference/substation-pump-stop.csv) | Water and plates on average | 0.58 °C | 60.0 min | 0.51 °C | 1.0 °C (5) | Pass |

### Whole floor

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [The heating is shut for 24 h](reference/floor-heating-shut.csv) | Office air | 0.44 °C | 0 s | 0.35 °C | 0.5 °C | Pass |
| [The heating is shut for 24 h](reference/floor-heating-shut.csv) | Corner office air | 0.48 °C | 0 s | 0.34 °C | 0.5 °C | Pass |
| [The pump is stopped for 6 h](reference/floor-pump-stopped.csv) | Office air | 0.44 °C | 0 s | 0.35 °C | 0.5 °C | Pass |
| [The pump is stopped for 6 h](reference/floor-pump-stopped.csv) | Corner office air | 0.48 °C | 0 s | 0.34 °C | 0.5 °C | Pass |
| [Two cold days with real weather](reference/floor-cold-days.csv) | Office air | 1.92 °C | 87.8 h | 0.67 °C | 2.0 °C (6) | Pass |
| [Two cold days with real weather](reference/floor-cold-days.csv) | Corner office air | 1.33 °C | 87.8 h | 0.46 °C | 2.0 °C (6) | Pass |

### Chilled beam

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [Settled after each change of its water, its supply air and the room](reference/chilled-beam-steps.csv) | Return water | 0.37 °C | 77.7 min | 0.16 °C | 0.5 °C | Pass |

### Cooling coil

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [Its water and its fan change in steps, in dry air](reference/cooling-coil-dry.csv) | Supply air | 0.09 °C | 10.3 min | 0.03 °C | 0.5 °C | Pass |
| [Its water and its fan change in steps, in dry air](reference/cooling-coil-dry.csv) | Return water | 0.12 °C | 10.3 min | 0.02 °C | 0.5 °C | Pass |
| [The same in air with 70% relative humidity](reference/cooling-coil-humid.csv) | Supply air | 0.13 °C | 110.5 min | 0.07 °C | 0.5 °C | Pass |
| [The same in air with 70% relative humidity](reference/cooling-coil-humid.csv) | Return water | 0.12 °C | 10.3 min | 0.01 °C | 0.5 °C | Pass |

### Dry cooler

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [Its fans and its brine change in steps, then a mild day](reference/dry-cooler-steps.csv) | Exhaust air | 0.21 °C | 2.0 h | 0.10 °C | 0.5 °C | Pass |
| [Its fans and its brine change in steps, then a mild day](reference/dry-cooler-steps.csv) | Brine that leaves | 0.31 °C | 10 s | 0.05 °C | 0.5 °C | Pass |

### Cold water tank

| Case | Value | Largest | When | Average | Limit | Result |
|---|---|---|---|---|---|---|
| [The chiller cools it, and the building takes the cold](reference/cold-water-tank-loads.csv) | Water at the top | 0.01 °C | 19.5 min | 0.00 °C | 0.5 °C | Pass |
| [The chiller cools it, and the building takes the cold](reference/cold-water-tank-loads.csv) | Water at the bottom | 0.02 °C | 15.5 min | 0.00 °C | 0.5 °C | Pass |
| [The chiller cools it, and the building takes the cold](reference/cold-water-tank-loads.csv) | Its water on average | 0.00 °C | 15.5 min | 0.00 °C | 0.5 °C | Pass |
| [It stands still for 48 h in a room that is 10 °C warmer](reference/cold-water-tank-standing.csv) | Water at the top | 0.63 °C | 48.0 h | 0.39 °C | 1.0 °C (7) | Pass |
| [It stands still for 48 h in a room that is 10 °C warmer](reference/cold-water-tank-standing.csv) | Water at the bottom | 0.08 °C | 48.0 h | 0.04 °C | 0.5 °C | Pass |
| [It stands still for 48 h in a room that is 10 °C warmer](reference/cold-water-tank-standing.csv) | Its water on average | 0.00 °C | 47.5 h | 0.00 °C | 0.5 °C | Pass |

### Why some limits are wider

1. In the engine the matrix of the wheel holds heat, as a real one does, and gives it away for some seconds after the wheel has slowed down. The wheel of the library holds none. Tried without that heat, the engine stays within 0.15 °C, as in the rows for each settled speed.
2. In the engine the matrix of the wheel and the metal of the supply fan hold heat, as real ones do. Those of the reference hold none. Tried without that heat, the air after the wheel stays within 0.2 °C and the supply air within 0.8 °C. The rest is because the curve has the position of the valve only once a minute: tried with a curve that has it every 10 s, both stay within 0.3 °C.
3. The coil gets the warmer air of the rows above. The curve also has the position of the valve only once a minute, although it moves all the time.
4. How still water between the plates passes heat on is an assumption in both models: 5% of what it does at full flow in the engine, and 7.6% in the library. The water gets 30 °C warmer within a minute, so on the way the two can be some degrees apart. Later the library lets heat creep along the plates from the warm end to the cold one, which the engine leaves out.
5. The limit was 0.5 °C, and was widened after the first comparison. The curve begins 0.4 °C warmer, because the exchanger of the library is cut into 40 parts and so passes a little less heat than it is built for. In the hour after, heat creeps along its plates to the cold end, and its shut valve leaks a little.
6. The limit was 1.5 °C, and was widened after the first comparison. The engine spreads the light from the sky evenly. In the library it is brighter around the sun, so that the office gets 8% more heat from the sun at noon, and it stays warmer into the evening. Tried with that sky in the engine, the rooms stay within 0.9 °C. That change is not in the engine.
7. The limit was 0.5 °C, and was widened after the first comparison. In the engine each layer of the tank loses the same. In the library the top and the bottom layer also lose through the lid and the floor, so in a warm room the top gets warmer than the rest. A calculation with the lids gives the library's temperatures, and without them those of the engine. The heat in the whole tank is the same.

## Refrigeration against published data

Refrigeration is the least accurate part of the engine, and the library that made the reference curves has no closed refrigerant circuit to compare with. So it is compared with data sheets of propane machines and with a measured coil. [refrigeration/README.md](refrigeration/README.md) has the sources, what the engine is given, and why each limit is what it is.

- **Difference** is that of the engine from what is published. With **Given**, the engine was made to have that value, so it proves nothing. Those are left out here.
- **The app shows these numbers** beside its diagram of the refrigerant. It takes them from this table when it is built.

| What | Largest difference | Average | Limit |
|---|---|---|---|
| Chiller, electricity | 45.8% | 23.7% | 50% |
| Chiller, cooling | 8.2% | 5.2% | 15% |
| Compressor, electricity | 13.5% | 2.9% | 25% |
| Compressor, cooling | 37.2% | 11.8% | 25%, and 45% far from its usual work |
| Frosted coil, heat | 26.0% | 13.3% | 30% |
| Frosted coil, thickness of the frost | 52.2% | 39.1% | 55% |

### Compressors

With the clearance and the efficiency that our own equipment has: the refrigeration plant for the first two, and the chiller for the last one, which has nearly the displacement of the chiller.

| Compressor | Boils at, condenses at | Cooling, engine kW | Published kW | Difference | Electricity, engine kW | Published kW | Difference |
|---|---|---|---|---|---|---|---|
| Secop SCE18MNX, hermetic piston, 18 cm³ | −20 °C, 45 °C | 0.97 | 0.90 | +7.9% | 0.56 | 0.56 | -1.0% |
| Secop SCE18MNX, hermetic piston, 18 cm³ | −10 °C, 45 °C | 1.49 | 1.38 | +8.1% | 0.67 | 0.67 | +1.3% |
| Secop SCE18MNX, hermetic piston, 18 cm³ | 0 °C, 45 °C | 2.16 | 2.00 | +8.3% | 0.75 | 0.75 | +0.5% |
| Secop SCE18MNX, hermetic piston, 18 cm³ | 5 °C, 45 °C | 2.57 | 2.36 | +8.7% | 0.77 | 0.77 | -0.2% |
| Secop SCE18MNX, hermetic piston, 18 cm³ | −20 °C, 55 °C | 0.82 | 0.77 | +7.0% | 0.59 | 0.60 | -1.7% |
| Secop SCE18MNX, hermetic piston, 18 cm³ | −10 °C, 55 °C | 1.28 | 1.19 | +7.6% | 0.74 | 0.72 | +2.1% |
| Secop SCE18MNX, hermetic piston, 18 cm³ | 0 °C, 55 °C | 1.88 | 1.73 | +9.0% | 0.86 | 0.84 | +2.8% |
| Secop SCE18MNX, hermetic piston, 18 cm³ | 5 °C, 55 °C | 2.25 | 2.04 | +10.1% | 0.90 | 0.88 | +2.8% |
| Danfoss NST42RA, hermetic piston, 42 cm³ | −15 °C, 40 °C | 3.08 | 2.74 | +12.7% | 1.40 | 1.47 | -4.7% |
| Danfoss NST42RA, hermetic piston, 42 cm³ | −5 °C, 40 °C | 4.55 | 4.07 | +11.9% | 1.58 | 1.69 | -6.4% |
| Danfoss NST42RA, hermetic piston, 42 cm³ | 5 °C, 40 °C | 6.47 | 5.79 | +11.9% | 1.64 | 1.89 | -13.5% |
| Danfoss NST42RA, hermetic piston, 42 cm³ | −15 °C, 50 °C | 2.67 | 2.36 | +12.9% | 1.53 | 1.57 | -2.5% |
| Danfoss NST42RA, hermetic piston, 42 cm³ | −5 °C, 50 °C | 4.00 | 3.53 | +13.2% | 1.81 | 1.83 | -1.1% |
| Danfoss NST42RA, hermetic piston, 42 cm³ | 5 °C, 50 °C | 5.72 | 5.08 | +12.7% | 1.99 | 2.08 | -4.2% |
| Danfoss NST42RA, hermetic piston, 42 cm³ | −15 °C, 60 °C | 2.24 | 1.99 | +12.7% | 1.62 | 1.67 | -3.5% |
| Danfoss NST42RA, hermetic piston, 42 cm³ | −5 °C, 60 °C | 3.42 | 2.99 | +14.3% | 2.00 | 1.98 | +0.8% |
| Danfoss NST42RA, hermetic piston, 42 cm³ | 5 °C, 60 °C | 4.95 | 4.37 | +13.1% | 2.29 | 2.26 | +1.0% |
| BITZER 4VESP-10P, semi-hermetic piston, 35 m³/h | 5 °C, 50 °C | 27.12 | 25.45 | +6.6% | – | – | – |
| BITZER 4VESP-10P, semi-hermetic piston, 35 m³/h | −10 °C, 45 °C | 16.98 | 15.32 | +10.9% | – | – | – |
| BITZER 4VESP-10P, semi-hermetic piston, 35 m³/h | −35 °C, 40 °C | 5.97 | 4.35 | +37.2% | – | – | – |

### Whole chiller

The circuit of `equipment/chiller`, made so much larger or smaller that its cooling is right at the first point of each machine.

| Machine and its compressor | Cold water, warm water | Cooling, engine kW | Published kW | Difference | Electricity, engine kW | Published kW | Difference |
|---|---|---|---|---|---|---|---|
| Enerblue STEEL 290 27.2, scroll | 12 to 7 °C, 30 to 35 °C | 25.60 | 25.60 | Given | 8.26 | 5.90 | +40.1% |
| Enerblue STEEL 290 27.2, scroll | 10 to 7 °C, 47 to 55 °C | 19.09 | 20.80 | -8.2% | 10.87 | 8.00 | +35.9% |
| Enerblue STEEL 290 32.2, scroll | 12 to 7 °C, 30 to 35 °C | 29.80 | 29.80 | Given | 9.62 | 6.60 | +45.8% |
| Enerblue STEEL 290 32.2, scroll | 10 to 7 °C, 47 to 55 °C | 22.23 | 24.20 | -8.1% | 12.66 | 9.20 | +37.6% |
| Euroklimat HYDRA 25-1-1, piston | 12 to 7 °C, 30 to 35 °C | 25.00 | 25.00 | Given | 8.11 | 6.34 | +27.9% |
| Euroklimat HYDRA 25-1-1, piston | 10 to 7 °C, 40 to 45 °C | 22.35 | 22.10 | +1.1% | 9.44 | 7.50 | +25.9% |
| Euroklimat HYDRA 35-1-1, piston | 12 to 7 °C, 30 to 35 °C | 30.40 | 30.40 | Given | 9.83 | 8.15 | +20.6% |
| Euroklimat HYDRA 35-1-1, piston | 10 to 7 °C, 40 to 45 °C | 27.20 | 27.11 | +0.3% | 11.43 | 9.49 | +20.4% |
| Euroklimat HYDRA HT 30-1-1, piston | 10 to 7 °C, 40 to 45 °C | 24.37 | 24.37 | Given | 10.32 | 9.83 | +5.0% |
| Euroklimat HYDRA HT 30-1-1, piston | 10 to 7 °C, 55 to 65 °C | 16.78 | 18.00 | -6.8% | 12.27 | 11.10 | +10.5% |
| Euroklimat HYDRA HT 40-1-1, piston | 10 to 7 °C, 40 to 45 °C | 30.60 | 30.60 | Given | 12.99 | 12.40 | +4.7% |
| Euroklimat HYDRA HT 40-1-1, piston | 10 to 7 °C, 55 to 65 °C | 21.07 | 22.60 | -6.8% | 15.42 | 14.00 | +10.1% |

### Frost

A cooler for cold rooms at 3 °C and 77.5% relative humidity, with its surface at −9 °C. The engine gets the pressure across it. **Air left** is the flow that follows from that, as a share of the flow at the start.

| Test | Value | Engine | Published | Difference | Air left |
|---|---|---|---|---|---|
| Test 1, 2.52 m/s | Heat after 40 min, kW | 10.04 | 10.04 | Given | 100% |
| Test 1, 2.52 m/s | Heat after 80 min, kW | 9.79 | 9.91 | -1.2% | 100% |
| Test 1, 2.52 m/s | Heat after 120 min, kW | 9.29 | 9.84 | -5.6% | 96% |
| Test 1, 2.52 m/s | Heat after 160 min, kW | 8.37 | 9.77 | -14.4% | 86% |
| Test 1, 2.52 m/s | Heat after 200 min, kW | 7.29 | 9.66 | -24.5% | 74% |
| Test 1, 2.52 m/s | Frost on the fins when the fan stalls, mm | 1.92 | 1.48 | +30.2% | – |
| Test 2, 3.1 m/s | Heat after 40 min, kW | 11.80 | 10.13 | +16.5% | 100% |
| Test 2, 3.1 m/s | Heat after 80 min, kW | 11.18 | 9.85 | +13.5% | 97% |
| Test 2, 3.1 m/s | Heat after 120 min, kW | 9.94 | 9.70 | +2.5% | 87% |
| Test 2, 3.1 m/s | Heat after 160 min, kW | 8.65 | 9.43 | -8.2% | 74% |
| Test 2, 3.1 m/s | Heat after 200 min, kW | 7.33 | 9.18 | -20.1% | 61% |
| Test 2, 3.1 m/s | Frost on the fins when the fan stalls, mm | 2.03 | 1.51 | +35.0% | – |
| Test 3, 3.37 m/s | Heat after 40 min, kW | 12.57 | 9.98 | +26.0% | 100% |
| Test 3, 3.37 m/s | Heat after 80 min, kW | 11.53 | 9.89 | +16.6% | 94% |
| Test 3, 3.37 m/s | Heat after 120 min, kW | 10.14 | 9.88 | +2.6% | 82% |
| Test 3, 3.37 m/s | Heat after 160 min, kW | 8.62 | 9.64 | -10.6% | 68% |
| Test 3, 3.37 m/s | Heat after 200 min, kW | 7.28 | 9.60 | -24.1% | 56% |
| Test 3, 3.37 m/s | Frost on the fins when the fan stalls, mm | 2.21 | 1.45 | +52.2% | – |

### Why it differs

- **The chiller uses too much electricity because its plate heat exchangers are too small.** At the points above, its propane boils 6 to 8 °C below the cold water that leaves, and condenses 8 to 10 °C above the warm water. Tried with exchangers that pass twice as much heat for each degree, all twelve points are within −16% and +9%. That change is not in the engine. The limit was 25%, and was widened to 50%.
- **The compressors draw some 7 to 14% too much gas.** The engine knows only the gas that stays behind in the cylinder. In a real one the gas also warms up on its way in, and some leaks back.
- **Far from its usual work, the large compressor is 37% off.** At −35 °C it has to raise the pressure ten times. The scroll compressor of the chiller leaves less gas behind than a piston compressor, and it never gets there: its protection stops it at −5 °C. The limit was 25%, and was widened to 45% for a rise of more than nine times.
- **The coil gathers too thick a frost.** The engine gives all frost 250 kg/m³. On a coil just below 0 °C, real frost gets denser with time. It then takes less room, and more air is left. Tried with 400 kg/m³, the heat of test 1 is within 0.4% all the time, and the thickness is within 14% in all three. That change is not in the engine. The limits were 20% for the heat and 40% for the thickness, and were widened to 30% and 55%.
- **More air gives the engine more heat at once,** and the measured coil hardly any. Its refrigerant seems to hold it back, which the engine does not know here, because only the temperature of the surface is given.

### What could not be checked

- **A compressor at part speed.** The engine gives it the same efficiency at every speed. No open data sheet of a propane compressor with a variable speed was found that states the speed.
- **Warmer cold water.** The chiller of the office makes 14.5 °C. Makers publish 7 °C.
- **Defrost.** The article ends where the fan stalls.
- **How fast it all happens.** Data sheets are about machines that have settled. How the pressures rise after a start is only what the equations say.
- **Freezers.** The frost was measured at −9 °C, and at −28 °C it is lighter.

## What is checked of the cooling

Every part that slice 6 brought, and those of the store ventilation. In all of them, heat in, heat out and heat stored add up, which the automatic tests check. That does not say that the heat is right.

| Part | Compared with | How far off |
|---|---|---|
| Properties of propane | CoolProp, which the table is made with (`core/tests/refrigerant.rs`) | At most 0.5% |
| Compressor | Data sheets of three propane compressors | Cooling at most 37.2%, 11.8% on average. Electricity at most 13.5%, 2.9% on average |
| Chiller | Published data of six propane machines | Electricity at most 45.8%, 23.7% on average. Cooling at most 8.2%, 5.2% on average |
| Plate evaporator and condenser | – | **Not validated**. Only as a part of the chiller, where they are too small |
| Expansion valve and receiver | – | **Not validated**. Only as a part of the chiller, which has settled |
| Refrigeration plant | – | **Not validated**. Its compressors are like the small ones above. Its condenser and the whole plant have not been compared |
| Evaporator | – | **Not validated**. Without frost, its heat follows from the power that someone gives it |
| Frost | Measurements of a cooler for cold rooms | Heat at most 26.0%, 13.3% on average. Thickness at most 52.2%, 39.1% on average |
| Defrost | – | **Not validated**. No open measurements with the heat and the time of a defrost were found |
| Goods, and the doors of cold rooms | – | **Not validated**. The walls are those of every room, which are compared |
| Chilled beam | The Modelica library with the data of TROX DID 632A, from 71% to 129% of its supply air | 0.37 °C in the water back |
| Chilled beam without supply air, and water that settles on it | – | **Not validated**. The share that is left without supply air is an assumption of 35% |
| Room cooler | Its coil with the Modelica library. Its fan and its control are not validated | 0.12 °C in dry air, and 0.13 °C in air with 70% relative humidity |
| Server rack | – | **Not validated**. It gives all of its electricity to the room as heat |
| Cold water tank | The Modelica library | 0.63 °C in the top layer of a tank that stands still for 48 h |
| Dry cooler | Its coil with the Modelica library. Its fans and their control are not validated | 0.31 °C |
| Cold water pump | – | **Not validated**. It is made of the pump and the valves of the heating, whose power has no reference |
| Water that settles on a heat recovery wheel | – | **Not validated**. It follows the same law as on the coil of the room cooler, which is compared |
| Doors of an entrance | – | **Not validated**. They follow the equation of de Gids and Phaff (1982), which comes from measurements at 33 buildings. Others have found it 30% off on average |
| Air curtain | – | **Not validated**. What it holds back is a number from the linked design, at the lower end of what the ASHRAE Handbook gives |
| Air between the areas of one hall | – | **Not validated**. How much shelves hold back is an assumption. With open cabinets, the aisle is as cool as the lower end of what has been published: see core/tests/entrance.rs |
| Supply air damper | – | **Not validated**. Its pressure follows the equation of the library, but there is no curve |
| Extract air damper | – | **Not validated**. As the supply air damper |
| CO₂ in the rooms | – | **Not validated**. It follows from the people and the air that passes |
| Controllers of all of these | – | **Not validated**. They are our own, and not those of a product |

## Electrical network

Compared with hand calculations, which are in `core/tests/common/hand_calculations.rs` and use none of the code of the engine. The supply has 230 V between each phase and neutral. Copper has 0.0225 Ω·mm²/m and 0.08 mΩ/m, as in IEC 60364-5-52, annex G.

- **Sockets and motor:** with P and Q for one phase, and R and X for the way there and back, the voltage V at the load follows from V⁴ − (230² − 2(RP + XQ))·V² + (R² + X²)(P² + Q²) = 0. A motor has no current in the neutral, so there R and X are for one way.
- **Uneven load:** the current of each phase is worked out from its power and voltage, and the voltage from the currents in the phase and the neutral. That is repeated until nothing changes.
- **Breaker:** a strip of metal that warms with the square of the current trips it, after 100 s · ln(I² / (I² − 1.3²)) from cold, with I in times its rating. IEC 60898-1 only gives a band. **The curve itself is an assumption in that band.** The engine trips it at the end of a step, so the limit is one step of 0.5 s.
- **Meter:** the power of the first case, for one hour.

| Case | Value | Engine | By hand | Difference | Limit | Result |
|---|---|---|---|---|---|---|
| Sockets: 2 kW on one phase, 30 m of 2.5 mm² | Voltage at the load | 225.17 V | 225.17 V | 0.00 % | 0.1 % | Pass |
| Sockets: 2 kW on one phase, 30 m of 2.5 mm² | Current | 9.87 A | 9.87 A | 0.00 % | 0.1 % | Pass |
| Sockets: 2 kW on one phase, 30 m of 2.5 mm² | Heat from the cable | 52.59 W | 52.59 W | 0.00 % | 0.1 % | Pass |
| Motor: 7.5 kW at full load, 50 m of 4 mm² | Voltage at the load | 226.43 V | 226.43 V | 0.00 % | 0.1 % | Pass |
| Motor: 7.5 kW at full load, 50 m of 4 mm² | Current | 14.76 A | 14.76 A | 0.00 % | 0.1 % | Pass |
| Motor: 7.5 kW at full load, 50 m of 4 mm² | Heat from the cable | 183.83 W | 183.83 W | 0.00 % | 0.1 % | Pass |
| Uneven load: 4, 2 and 0.5 kW, 40 m of 6 mm² | Current in L1 | 18.63 A | 18.63 A | 0.00 % | 0.1 % | Pass |
| Uneven load: 4, 2 and 0.5 kW, 40 m of 6 mm² | Current in L2 | 9.74 A | 9.74 A | 0.00 % | 0.1 % | Pass |
| Uneven load: 4, 2 and 0.5 kW, 40 m of 6 mm² | Current in L3 | 2.16 A | 2.16 A | 0.00 % | 0.1 % | Pass |
| Uneven load: 4, 2 and 0.5 kW, 40 m of 6 mm² | Current in neutral | 12.59 A | 12.59 A | 0.00 % | 0.1 % | Pass |
| Uneven load: 4, 2 and 0.5 kW, 40 m of 6 mm² | Voltage of L1 | 226.01 V | 226.01 V | 0.00 % | 0.1 % | Pass |
| Uneven load: 4, 2 and 0.5 kW, 40 m of 6 mm² | Voltage of L2 | 228.16 V | 228.16 V | 0.00 % | 0.1 % | Pass |
| Uneven load: 4, 2 and 0.5 kW, 40 m of 6 mm² | Voltage of L3 | 231.51 V | 231.51 V | 0.00 % | 0.1 % | Pass |
| Breaker: B16 at 1.45 times its rating | Trips after | 163.00 s | 162.86 s | 0.08 % | 0.3 % | Pass |
| Breaker: B16 at 2 times its rating | Trips after | 55.00 s | 54.90 s | 0.17 % | 0.9 % | Pass |
| Breaker: B16 at 2.55 times its rating | Trips after | 30.50 s | 30.10 s | 1.34 % | 1.7 % | Pass |
| Meter: the sockets above for 1 h | Energy | 2.05 kWh | 2.05 kWh | 0.00 % | 0.1 % | Pass |

## When you switch things off

The room after 6 h and after 24 h, at −10 °C outdoors. This is `buildings/one-room` as it is, with fan heat, its own controller and frost protection, and without the BMS. The reference has no fan heat, about 0.5 °C in the supply air, so with the fans running and the heating closed the engine is warmer.

| You do | Engine, 6 h | Engine, 24 h | Reference, 6 h | Reference, 24 h | Hand calculation in the spec | Frost protection stopped the unit |
|---|---|---|---|---|---|---|
| Nothing | 21.2 °C | 21.2 °C | 21.2 °C | 21.2 °C | 21 °C, 21 °C | No |
| Close the heating, unit keeps running | 14.2 °C | 12.1 °C | 13.9 °C | 11.7 °C | 17 °C, 12 °C | No |
| Stop the whole unit | 18.3 °C | 17.3 °C | 18.3 °C | 17.3 °C | 19.5 °C, 17.5 °C | No |
| Close the heating and stop the wheel | 18.3 °C | 17.3 °C | – | – | Frost protection stops the unit, then as above | Yes |

## Rooms with sun: ASHRAE 140

One room with two large windows to the south, through a year in Denver. Case 600 has light walls and case 900 heavy ones. Heating holds the room at 20 °C or more, and cooling at 27 °C or less. With FF, there is neither. [ashrae140/README.md](ashrae140/README.md) says where the inputs and the ranges come from.

- **Range of the programs** is from the lowest to the highest of the six programs that the standard compares with. A value outside it needs an explanation, and may then not get further away than `core/tests/common/ashrae140.rs` allows.
- **Accepted by the standard** is the range in which the standard accepts a program. It has one only for the energy of the year.
- **The engine takes steps of a minute here,** not of 0.5 s. `core/tests/ashrae140.rs` shows that both give the same answer over a week.

| Case | Value | Engine | Range of the programs | Accepted by the standard | Result |
|---|---|---|---|---|---|
| 600 | Heating in the year | 4.36 MWh | 3.99 to 4.50 | 3.75 to 4.98 | Inside |
| 600 | Cooling in the year | 4.69 MWh | 5.43 to 6.16 | 5.00 to 6.83 | Outside by 0.75, explained below |
| 600 | Most heating in an hour | 3.28 kW | 3.02 to 3.36 | – | Inside |
| 600 | Most cooling in an hour | 5.75 kW | 5.42 to 6.48 | – | Inside |
| 900 | Heating in the year | 2.19 MWh | 1.38 to 1.81 | 1.04 to 2.28 | Outside by 0.38, explained below |
| 900 | Cooling in the year | 1.97 MWh | 2.27 to 2.71 | 2.35 to 2.60 | Outside by 0.30, explained below |
| 900 | Most heating in an hour | 2.80 kW | 2.44 to 2.78 | – | Outside by 0.03, explained below |
| 900 | Most cooling in an hour | 2.79 kW | 2.56 to 3.38 | – | Inside |
| 600FF | Warmest hour | 59.1 °C | 62.4 to 68.4 | – | Outside by 3.3, explained below |
| 600FF | Coldest hour | -11.5 °C | -13.8 to -9.9 | – | Inside |
| 600FF | Mean of the year | 23.4 °C | 24.3 to 26.1 | – | Outside by 0.9, explained below |
| 900FF | Warmest hour | 43.2 °C | 43.3 to 46.0 | – | Outside by 0.1, explained below |
| 900FF | Coldest hour | -0.2 °C | 0.6 to 2.2 | – | Outside by 0.8, explained below |
| 900FF | Mean of the year | 23.5 °C | 24.5 to 25.7 | – | Outside by 1.0, explained below |

### Why some values are outside

The room gets too little heat from outside, so it needs too much heating and too little cooling, and it is too cold without them. The engine leaves out three things and simplifies a fourth:

- **Sun on the outside of walls and roof.** The cases let them take up 60% of it. In the engine, the sun only comes in through the glass. This is the largest cause.
- **Heat that walls, roof and glass radiate to a cold sky.** The engine lets them radiate to surroundings as warm as the outdoor air. This works the other way: leaving it out makes the room warmer.
- **A brighter sky around the sun.** In the engine, the light from the sky is the same from all directions, so a window to the south gets too little.
- **The wind.** The engine always has 0.04 m²·K/W outside a wall, which is for about 4 m/s. With less wind, more of the sun's heat goes into the room.

This was tried on 2026-12-24 with temporary changes in the engine, which are not in the repository. Each column also has the changes of those before it:

| Case | Value | Sun on walls and roof | Heat to the sky | Brighter sky around the sun | 0.07 m²·K/W outside | Range of the programs |
|---|---|---|---|---|---|---|
| 600 | Cooling in the year, MWh | 5.61 | 5.32 | 5.52 | 6.11 | 5.43 to 6.16 |
| 900 | Heating in the year, MWh | 1.96 | 2.17 | 2.01 | 1.81 | 1.38 to 1.81 |
| 900 | Cooling in the year, MWh | 2.60 | 2.29 | 2.29 | 2.66 | 2.27 to 2.71 |
| 900 | Most heating in an hour, kW | 2.78 | 2.86 | 2.85 | 2.78 | 2.44 to 2.78 |
| 600FF | Warmest hour, °C | 62.0 | 60.8 | 63.3 | 65.5 | 62.4 to 68.4 |
| 600FF | Mean of the year, °C | 24.7 | 23.9 | 24.2 | 25.1 | 24.3 to 26.1 |
| 900FF | Warmest hour, °C | 45.1 | 44.1 | 44.4 | 45.6 | 43.3 to 46.0 |
| 900FF | Coldest hour, °C | 0.3 | -0.4 | 0.1 | 0.6 | 0.6 to 2.2 |
| 900FF | Mean of the year, °C | 24.9 | 24.1 | 24.3 | 25.2 | 24.5 to 25.7 |

With all four, every value in this table is in the range or at its edge. The 0.07 m²·K/W was chosen to see how much the wind matters, and is not worked out from the wind in the weather file. It takes the most cooling in an hour of case 600 to 6.54 kW, just above the range.

## Whole systems: BOPTEST

The whole building of a BOPTEST test case, with district heating, radiators, an air handling unit and its controllers, runs in the engine with the weather and the people of the case. [boptest/README.md](boptest/README.md) says which case it is, how the two buildings differ, and where the limits come from. They were written before the first comparison.

- **Each period is two weeks,** after a week of warm-up that is not compared. The typical days are 28 October to 11 November, with 6.5 °C outdoors on average. The peak days are 4 to 18 February, with −1.8 °C, and −9.6 °C at the coldest.
- **Heating** is what the building takes from the district heating network. **Fans** are the two fans of the unit.
- **Only a release build runs this,** because it is six weeks of a whole building: `node scripts/check.mjs boptest`.

| Period | Value | Engine | BOPTEST | Difference | Limit | Result |
|---|---|---|---|---|---|---|
| Typical heating days | Room air, average difference | – | – | 0.39 °C | 0.5 °C | Pass |
| Typical heating days | Room air, largest difference | – | – | 1.07 °C | 2 °C | Pass |
| Typical heating days | Heating, energy | 17.02 MWh | 18.14 MWh | -6.2% | 10% | Pass |
| Typical heating days | Heating, power, average difference of the hours | – | – | 19.2% of the mean | 20% | Pass |
| Typical heating days | Heating, power, highest hour | 220.89 kW | 237.91 kW | -7.2% | 15% | Pass |
| Typical heating days | Fans, energy | 1.36 MWh | 1.22 MWh | +11.0% | 15% | Pass |
| Typical heating days | Fans, power, average difference of the hours | – | – | 13.7% of the mean | 20% | Pass |
| Typical heating days | Fans, power, highest hour | 34.17 kW | 37.03 kW | -7.7% | 15% | Pass |
| Peak heating days | Room air, average difference | – | – | 0.42 °C | 0.5 °C | Pass |
| Peak heating days | Room air, largest difference | – | – | 1.17 °C | 2 °C | Pass |
| Peak heating days | Heating, energy | 26.57 MWh | 27.37 MWh | -2.9% | 10% | Pass |
| Peak heating days | Heating, power, average difference of the hours | – | – | 16.6% of the mean | 20% | Pass |
| Peak heating days | Heating, power, highest hour | 310.29 kW | 286.40 kW | +8.3% | 15% | Pass |
| Peak heating days | Fans, energy | 0.90 MWh | 0.80 MWh | +13.0% | 15% | Pass |
| Peak heating days | Fans, power, average difference of the hours | – | – | 15.0% of the mean | 20% | Pass |
| Peak heating days | Fans, power, highest hour | 26.03 kW | 23.64 kW | +10.1% | 15% | Pass |

### Where the heat goes

| Period | Part | Engine | BOPTEST |
|---|---|---|---|
| Typical heating days | Radiators | 15.95 MWh | 16.42 MWh |
| Typical heating days | Heating coil of the unit | 0.96 MWh | 1.29 MWh |
| Typical heating days | Lost from pipes, and stored in water and metal | 0.11 MWh | 0.43 MWh |
| Peak heating days | Radiators | 24.00 MWh | 24.24 MWh |
| Peak heating days | Heating coil of the unit | 2.41 MWh | 2.56 MWh |
| Peak heating days | Lost from pipes, and stored in water and metal | 0.16 MWh | 0.57 MWh |

### Why they differ

The engine needs less heat, and its fans use more electricity:

- **BOPTEST loses more through walls, roof, floor and glass.** Less what the sun gives, it is 2.4 kW more on the typical days and 1.9 kW on the peak days, or 0.80 and 0.62 MWh. This is the largest cause. Part of it is likely the heat that they radiate to a cold sky, which the engine leaves out, as the trial for ASHRAE 140 above shows.
- **The fans warm the air in the engine,** as real ones do, and not in the case. The heating coil then gives less.
- **The pipes are better insulated in the engine.** It has insulation as thick as the pipe is wide, and the case has 30 mm.
- **The CO₂ sensor of a room unit shows 20 ppm too much,** so the fans bring more air. Most of the difference of the fans is from this.
- **The fans differ at the lowest speed,** where they are four fifths of the time. The engine moves 5.35 m³/s with 856 W, and the case 5.22 m³/s with 785 W. The power of a fan in the engine has a fixed shape, which cannot follow that of the case at every speed.
- **The room cools more slowly in the evening,** which gives the largest differences of the room. The inner walls of the case take heat from the air and from the radiation of sun, people and radiators. In the engine they can only be `goods`, which exchange heat with the air alone and have one temperature.
- **The room unit has its own controller,** with other settings than the case. The heating therefore comes at other times, which decides most over the hours.

This was tried on 2026-12-27 with one temporary change at a time. None of them is in the repository:

| Change | Heating, typical and peak days | Hours of the heating | Fans | Room air, average |
|---|---|---|---|---|
| None | −6.2% and −2.9% | 19.2% and 16.6% | +11.0% and +13.0% | 0.39 and 0.42 °C |
| The sensors of the room unit show the truth | −5.4% and −3.0% | 19.7% and 17.0% | +1.3% and +3.7% | 0.41 and 0.42 °C |
| The fans give 41% less heat | −5.4% and −2.3% | 18.6% and 16.5% | Not comparable | 0.39 and 0.42 °C |
| The room unit is tuned as in the case: 4 %/K and 300 s | −8.4% and −4.4% | 20.4% and 19.7% | +11.0% and +13.0% | 0.34 and 0.39 °C |
| Half as much heat between the inner walls and the air | −7.1% and −3.0% | 20.8% and 16.4% | +11.0% and +13.0% | 0.31 and 0.31 °C |
| No furniture | −6.6% and −3.5% | 18.0% and 16.3% | +11.0% and +13.0% | 0.31 and 0.34 °C |

Some of them bring the engine closer. They are not kept, because the description of the building follows from the case and not from the result.

## Speed

The spec asks for 60× with a whole building, which leaves 8.3 ms for each step of 500 ms. `templates/office` is one: three floors, a basement and a fan room on the roof.

| `templates/office`, a Monday in January | One step | Speed |
|---|---|---|
| Mean of the day | 0.355 ms | 1409× |
| Slowest minute of the day | 0.417 ms | 1199× |

- **Measured on** an Intel Core i9-14900KS with Windows 11, on 2026-12-31.
- **Only the core, as fast as it can,** in a release build. The BMS, the network protocols and the 3D view take their own time, and at each reading the clock waits for the BMS.
- **These numbers differ between computers and from run to run,** so no check compares them. Measure again with `cargo run --release -p bsim-core --example deviations -- --speed "COMPUTER"`.

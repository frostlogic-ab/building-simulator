# CO₂ trial: the refrigeration plant against a measured store

The CO₂ plant of the supermarket is the hardest physics in Building Simulator, and it runs right around the critical point, where such calculations easily become unstable. This trial answers one question before the plant is built: do our shared refrigerant parts give the electricity and the heat that a real store measured, without breaking down?

**Pass** needs yearly electricity and recovered heat within 10% of the measured store. The spec calls this limit a proposal, so the reviewer confirms it.

The store is ICA Parkhallen in Örebro, measured from April 2024 to April 2025 and described in [N6].

## Results

The trial **passes** the 10% limit. All 365 days of the measured year, in MWh:

| | Trial | Measured | Difference |
|---|---|---|---|
| Electricity, compressors for chilled goods | 177.1 | 175 | +1.2% |
| Electricity, compressors for frozen goods | 39.3 | 39 | +0.9% |
| Electricity, both | 216.5 | 214 | +1.2% |
| Recovered heat | 181.8 | 175 | +3.9% |
| Heat to the boreholes, an input | 241.3 | 248 | −2.7% |

| Also asked | Found |
|---|---|
| Energy in and out | Equal within 0.001% on every day. Allowed: 0.5% |
| Table between its points | Within 0.3% of CoolProp, also within 2 °C of the critical point. Allowed: 1% |
| Outdoor temperature from 10 to 35 °C and back | No jump and no impossible value |
| Time for each step of 0.5 s | About 0.15 ms, with 10 smaller steps in it |

The high pressure was above the critical one 16% of the time, and 90 bar at most.

**The heat passes because of one assumption:** the store asks for heat only in the heating season. Without it the heat is far too high, see [below](#what-the-assumptions-are-worth). The electricity does not depend on it.

## How to run it

You need Rust. From the root of the repository:

```
cargo run --release --manifest-path trials/co2/Cargo.toml -- year
```

It runs all 365 days on half of the processors, prints the comparison, and ends with an error if something is more than 10% off, impossible, or does not add up. It took 16 minutes on 16 threads of an Intel Core i9-14900KS, while other programs were running too.

| Command after `--` | What it does |
|---|---|
| `year --every 14` | Only every 14th day, for a quick look |
| `year --heat-all-year`, `--no-boreholes`, `--return 28` | The year with another assumption, see [below](#what-the-assumptions-are-worth) |
| `sweep` | The outdoor temperature from 10 to 35 °C and back |
| `speed` | The time for each step, on one thread |
| `at 0` | Six hours at one outdoor temperature, with the state at every point |
| `loads` | The plant alone at fixed loads, without heat recovery and boreholes. `core/tests/co2_plant.rs` compares the equipment with these numbers |

The tests of the trial run with `cargo test --release` in `trials/co2/`. The table is checked by `cargo test -p bsim-core --test refrigerant`.

## Method

### The plant

One circuit with 25 parts, all of them shared parts of `core/src/physics/refrigerant/`. It is solved as a whole, in the normal steps of 0.5 s with smaller steps inside.

```
 4 compressors -> heat outlet -> outdoor cooler -> boreholes -> high pressure valve
   ^                                                                  |
   |<---------------- flash gas valve <------- gas ------------- receiver, 38 bar
   |<-- pipe <-- chilled cabinets, -10 °C <-- valve <-- liquid -------+
   |<-- 3 compressors <-- pipe <-- frozen cabinets, -33 °C <-- valve <+
```

| Control | Holds |
|---|---|
| Compressors, one rack for each level | The pressure at which CO₂ boils at −10 °C and at −33 °C |
| Expansion valves | Gas that leaves the cabinets 14 K warmer than it boils |
| High pressure valve | The high pressure, see below |
| Flash gas valve | 38 bar in the receiver |
| Fans of the outdoor cooler | 10 °C in the liquid before the high pressure valve, or as close as the air allows |
| Water through the heat outlet | The heat that the store asks for |

**The high pressure** is the higher of two rules, which meet at about 28 °C:

- **Below the critical point:** what condenses is 7 K warmer than the outdoor air, and at least 10 °C.
- **Close to it and above it:** `2.7 · t − 6.1` bar, where `t` is 7 K more than the outdoor temperature. This is equation 5 of the paper.

When all the water through the heat outlet is not enough for the store, the pressure rises until it is.

### New in the shared parts

None of it is special to CO₂.

- **A gas outlet** at the top of a receiver.
- **Heat transfer above the critical pressure.** Nothing condenses there, but near the critical temperature CO₂ still takes heat almost as well. It goes over smoothly into what holds below.
- **A count of the smaller steps** in a step.

### What comes from the paper

| Value | Used | Where |
|---|---|---|
| Evaporation, chilled and frozen | −10 °C and −33 °C | Table 1 |
| Largest cooling, chilled and frozen | 130 kW and 25 kW, for the size of the cabinets | Section 2.1 |
| Cooling through the year | Chilled 46 kW up to 0 °C, rising to 68 kW at 35 °C. Frozen 20 kW | Figure 7 |
| Heat for the store | Ventilation and radiators together 80 kW at −20 °C, 43 kW at 0 °C, 0 from 15 °C | Figure 7 |
| Superheat inside the cabinets and in the pipes after them | 14 K and 8 K | Table 1 |
| Efficiency of the compressors | 70% chilled, 63% frozen | Table 1 |
| Pressure in the receiver | 38 bar | Figure 4 |
| Cooling by the boreholes | An average for each month, 20 to 44 kW | Figure 6 |

### What is assumed

The assumptions were set before the first run of the year, and none was changed after it.

| Assumption | Why |
|---|---|
| The outdoor temperature is that of SMHI's station Örebro Flygplats, every hour | The paper has no numbers by the hour. Its lowest and highest values, −18.1 and 28.6 °C, are exactly those of this station in that year. Its average is not: the paper says 9.9 °C, the station 8.1 °C |
| The store asks for heat only from 24 September to 15 April | That is the heating season that figure 5 shows. At other times figure 7 would still give a demand on cool nights |
| Cooling follows only the outdoor temperature | Figure 7 is made like that. Opening hours and defrosts are not in it |
| The monthly borehole values are 5% lower than read from figure 6 | The year must give the 248 MWh of the text |
| The brine from the boreholes is 8 °C | Usual for boreholes. The paper has no number |
| One heat outlet, with water that comes back at 33 °C | The real plant has two. 33 °C is the return temperature of its old plant, and the only one in the paper |
| Sizes of pipes, receiver, coolers and compressors, and the heat stored in the cabinets | Chosen for 130 and 25 kW. The paper has none |

The electricity is that of the compressors, as in the measured numbers. Fans, pumps and cabinets are not in it.

Each day starts with a plant at rest. It runs for four hours before anything counts, which is enough for it to settle. This is what lets the days run side by side.

## Checks

### The table

The CO₂ table has 126 pressures between 6.5 and 150 bar, and they lie closer and closer around the critical one. The largest differences from CoolProp, halfway between its points and on 17 temperatures within 2 °C of the critical point:

| Temperature | Enthalpy | Volume | Entropy |
|---|---|---|---|
| 0.03% (0.1 °C) | 0.10% | 0.30% | 0.10% |

Temperature is compared in kelvin.

### A slow change of the outdoor temperature

From 10 to 35 °C and back, 2 K an hour, with the heat outlet in use below 15 °C:

| Outdoors | High pressure, up | down | Electricity, up | down |
|---|---|---|---|---|
| 15 °C | 60.3 bar | 60.3 bar | 24.3 kW | 24.3 kW |
| 20 °C | 67.6 bar | 67.7 bar | 28.0 kW | 28.1 kW |
| 22 °C | 72.5 bar | 72.6 bar | 30.3 kW | 30.4 kW |
| 23 °C | 75.2 bar | 75.2 bar | 31.5 kW | 31.6 kW |
| 25 °C | 80.6 bar | 80.6 bar | 33.9 kW | 33.9 kW |
| 30 °C | 94.1 bar | 94.1 bar | 39.6 kW | 39.6 kW |

The critical pressure is 73.8 bar, so the plant crosses it at about 22.5 °C. The largest change in one step of 0.5 s was 0.09 bar in the high pressure, 0.11 K in any temperature that was watched, and 0.03 kW in the electricity. No smaller step had to be taken again.

### Compared with a calculation by hand

A separate calculation with CoolProp alone, for a plant that is perfectly steady, with the same values from table 1. Electricity of the compressors for chilled goods, in kW:

| Outdoors | Trial | By hand | High pressure, trial and by hand |
|---|---|---|---|
| −15 °C | 25.7 | 25.0 | 85 and 83 bar |
| 0 °C | 21.9 | 22.2 | 73 and 74 bar |
| 12 °C | 17.5 | 17.5 | 56 and 56 bar |
| 20 °C | 23.5 | 23.6 | 68 and 67 bar |
| 24 °C | 28.2 | 28.3 | 78 and 78 bar |
| 28 °C | 32.8 | 33.0 | 89 and 88 bar |

### Time

On one thread of the same computer, for each step of 0.5 s:

| Outdoors | Time | Smaller steps | Taken again in halves |
|---|---|---|---|
| −15 °C | 0.15 ms | 10 | 0 |
| 0 °C | 0.15 ms | 10 | 0 |
| 12 °C | 0.15 ms | 10 | 0 |
| 24 °C, close to the critical point | 0.17 ms | 10 | 0 |
| 28 °C, above it | 0.13 ms | 10 | 0 |

The differences between the rows are no more than between two runs. In the whole year, no step needed more than 12 tries for its smaller steps. At 60 times real time a step may take about 8 ms, so the plant would use about 2% of that. This is the plant alone: 40 cabinets of their own will add to it.

## What the assumptions are worth

The same year with one assumption changed at a time, from every 14th day. Differences are from the measured store. Such a sample is itself off by up to about 2.5 percentage points: compare these rows with each other, not with the whole year.

| Changed | Electricity | Recovered heat |
|---|---|---|
| Nothing | +0.2% | +6.2% |
| The store asks for heat whenever figure 7 gives a demand, also in summer | +2.3% | **+37.3%** |
| Heating water comes back at 28 °C, not 33 °C | −2.5% | +6.2% |
| No cooling by the boreholes | +1.3% | +6.2% |

- **The heating season decides the heat.** Figure 7 with the outdoor temperatures of the whole year gives about 230 MWh, 31% more than was measured. Figure 5 shows the heat only from 24 September on, and calls that the heating season. In that time figure 7 gives 182 MWh. The season was chosen from figure 5 before the plant was run for the first time, but both sums were known by then. The paper does not say in words that the heating was off in summer.
- **The boreholes save far less here than in the paper:** about 1% of the electricity, where the paper calculates 14%. The likely reason is what they are compared with. Without boreholes, the paper cools the refrigerant no further than to where it condenses, or to 25 °C above the critical point. The outdoor cooler of the trial goes on to 10 °C when the air allows it. The trial does not test which is right.

## What this does not show

- **Recovered heat is nearly an input.** The plant gives what the store asks for, and that comes from figure 7. The number shows that the plant can give the heat at these temperatures, not that we can predict it. The electricity is the real test.
- **The cooling loads come from the same measurements** as the electricity. The authors' own model, with the same loads, was 1.7% and 2.6% above the measured values.
- **The high pressure follows the weather more than in the real plant.** Figure 8, read by eye, has about 73 bar at −10 °C, 70 at 0 °C and 65 at 8 °C. The trial has 81, 73 and 59. Too much in the cold and too little in mild weather partly cancel out over the year. A colder return from the store, and a controller that keeps the pressure up in mild weather, would explain both.
- **One store in one year.** Starts and stops, defrosts and failures are not in the trial.

## For slice 9

- The shared parts can carry the plant. The receiver with its gas outlet, and the control of the high pressure, can be taken over as they are.
- The gas outlet and CO₂ are not yet in the equipment format: `core/src/equipment/refrigeration.rs` needs both.
- Decide whether the outdoor cooler alone may cool the liquid to 10 °C, before the saving by the boreholes is shown to anyone.
- The return temperature of the heating water sets the high pressure in winter. Calculate it from the radiators and the ventilation, and do not fix it.

## Sources

- **[N6]** Steuer, Matos Martins, Strengbohm, Sawalha and Arias, "Supermarket retrofit of a refrigeration system with heat recovery and geothermal integration: A Swedish case study", Gustav Lorentzen Conference 2026: [paper](https://www.kth.se/polopoly_fs/1.1492715.1788335036!/GL26_0071.pdf).
- **Outdoor temperature:** SMHI, station 95130, [open data](https://www.smhi.se/data), CC BY 4.0. In `trials/co2/data/`; 54 missing hours are filled in with a straight line between their neighbours.

## Decision

**Pass**, on 2026-12-24, with the proposed limit of 10%: electricity +1.2% and recovered heat +3.9%. The plant can be built from the shared parts.

*Reviewer: confirm the limit of 10%, and that the store asks for heat only in the heating season.*

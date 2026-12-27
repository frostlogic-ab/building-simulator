# BOPTEST

A whole building with its heating and ventilation at work, compared with a reference building of [BOPTEST](https://github.com/ibpsa/project1-boptest), the test framework for building control of IBPSA. It is the third proof in section 6 of the spec. The results are in [deviations.md](../deviations.md#whole-systems-boptest).

## The case

**`singlezone_commercial_hydronic`:** a university building of 8,500 m² in Odense, Denmark, with the weather of Copenhagen. It was chosen because it is the only case with the same systems as the office template:

| Case | Heat from | Heat to the rooms | Air | Rooms |
|---|---|---|---|---|
| **`singlezone_commercial_hydronic`** | **District heating, through a heat exchanger** | **Radiators** | **A unit with a heat recovery wheel and a heating coil. CO₂ decides over its fans** | One |
| `multizone_office_simple_hydronic` | Heat pump | Fan coil units | A unit for each room, with heat recovery and coils | Two |
| `multizone_office_simple_air` | Heat pump | Heating coils in the ducts | One unit that mixes used and outdoor air. No heat recovery | Five |
| `multizone_office_complex_air` | Boilers | Heating coils in the ducts | As above, with a cooling tower | Fifteen |
| `multizone_residential_hydronic` | Gas boiler | Radiators | None | Eight |

The two office cases with several rooms have a heat pump that heats water, fan coil units, or units that send used air back. The program has none of these, so a comparison would be about parts that are not in it. **What this case cannot test is several rooms together.** `buildings/two-rooms` in [validation](../README.md) does that.

## The limits

Chosen on 2026-12-27, **before the engine was run with this building,** and committed first. They hold for each of the two periods.

| Value | Limit | Why |
|---|---|---|
| Room air, average difference | 0.5 °C | The spec asks this of a room with the heating off |
| Room air, largest difference | 2 °C | The setpoint goes up and down by 3 °C each working day, and each building has its own controller. An hour earlier or later on the way is about 1 °C. The sun adds up to 1 °C more, as in `buildings/two-rooms` |
| Heating energy | 10% | In ASHRAE 140, the programs of others are up to 13% from their middle for the heating of a heavy building |
| Heating power, average difference of the hours | 20% of the mean power | Twice that of the energy, because hours that are too high and too low do not cancel out |
| Heating power, highest hour | 15% | It is when the setpoint goes up, so the controller decides over it too |
| Fan energy | 15% | The power follows the flow to the power of about three. The CO₂ sensor of a room unit shows 20 ppm too much, so 4% more air is expected, and with it 12% more power |
| Fan power, average difference of the hours | 20% of the mean power | As for heating |
| Fan power, highest hour | 15% | As for the energy |

## How to run it

| What | Command |
|---|---|
| Compare the engine with the stored curves. Needs neither Docker nor BOPTEST | `cargo test -p bsim-core --release --test boptest -- --include-ignored` |
| Write the results in [deviations.md](../deviations.md) again | `cargo run --release -p bsim-core --example deviations` |
| Run BOPTEST and write the curves in `reference/` again. Docker must be running | `node validation/boptest/run-reference.mjs` |
| Run BOPTEST and compare with the stored curves, without writing | `node validation/boptest/run-reference.mjs --check` |

A plain `cargo test` only runs the first three hours, because the whole takes minutes in a debug build.

BOPTEST is a developer tool. It runs in a container that [Dockerfile](Dockerfile) describes, and no part of it is in the program or linked to it. The first time, `run-reference.mjs` downloads several hundred MB. `reference.py` runs inside the container and uses the test case directly, so no web service is needed.

## The periods

BOPTEST gives each case periods to compare. The curves are of its `typical_heat_day` and `peak_heat_day`: two weeks each, after a week of warm-up. The case runs with its own control. Each row is a quarter of an hour. Temperatures are those at the time of the row, and powers are the mean since the row before it.

| Curve | Warm-up from | Compared |
|---|---|---|
| `reference/typical-heat-days.csv` | Day 294 | Days 301 to 315 |
| `reference/peak-heat-days.csv` | Day 28 | Days 35 to 49 |

Day 0 is 1 January, which is a Monday in the case.

## What the test does

The building runs in the program as any other. `core/tests/common/boptest.rs` stands in for what is outside it:

- **The weather and the people** are those of the curves. The weather of the two periods is put into the engine as a weather year, with `add_year` in `core/src/physics/weather.rs`. The program itself never does that.
- **The building management system** writes three things, as in the case: the setpoint of the room, the temperature of the heating water (55 °C at −20 °C outdoors, 35 °C at 10 °C), and the speed of the fans, from 30% up, by CO₂.
- **Everything else is the program's own control:** the room unit with the valve of the radiators, the unit with its wheel and coil, and the valve of the substation.

## How the building differs from that of the case

The sources of the values are in the files of `building/` and `equipment/`. These are the choices behind them:

- **One room of 29 × 87 × 13 m.** Walls, windows and roof have the areas of the case. The room then holds 21% more air than the 27,200 m³ of the case.
- **The basement walls are part of the floor.** A room here has one floor and four sides, so the floor lets as much heat through as both, and holds as much. It faces the 10 °C of the ground.
- **The inner walls and the furniture are `goods` in the room.** They hold 941 MJ/K, but exchange heat only with the air, and not by radiation.
- **The g-value of the windows is 0.68.** The library calculates the sun through each of the three clear panes, and the engine needs one number. It follows from the glass in the library: each pane lets 0.834 through and reflects 0.075.
- **The leaks are equipment of their own,** `equipment/leaks`, because the program has no leaks in walls. Two small fans bring in outdoor air and take out as much. The case has 1.26 kg/s.
- **There are 2.8 people for each one of the case.** One gives off 64.6 l of CO₂ an hour in the case, and 20 l here. The heat of each is less by as much, so the sum is that of the case. It would take 3.23 people to give the same CO₂, but then there would be more than one for each m² of floor, which the program does not accept. The setpoint of the CO₂ is moved from 970 to 896 ppm and the controller is 15% stronger, which gives the same air.
- **The fans of the case do not warm the air.** Those of the program do.
- **The year is 2018,** because it begins on a Monday.

### What `equipment/changes.json` changes

The unit and the radiator are the types `ahu` and `radiator` of the program. Their sizes are for a room or a floor, so the test changes these values before it reads them. The files of the program stay as they are.

| Type | Value | Source |
|---|---|---|
| `ahu` | 175 Pa for each filter and 92 Pa for the wheel, at 25,833 l/s | Fitted together with the fans, see below. With the 80 Pa of the ducts in the unit, that is 347 Pa. The case has 350 Pa for the supply and 300 Pa for the extract, but there the loss is proportional to the flow, and here to its square |
| `ahu` | Fans of 38,750 l/s with an efficiency of 58.6%, and 280 Pa in `building/equipment.json` | Fitted to the fans of the case (`Data/AhuFanx4.mo`), see below |
| `ahu` | 0.1 Pa of air pressure over the coil | Its loss is in the filters, so that both sides are alike |
| `ahu` | 15 kPa of water pressure over the coil | `BuildingBase.mo` |
| `radiator` | 20 kPa of water pressure, and water out at 35 °C | `BuildingBase.mo` |
| `radiator` | Exponent 1.24, 35% as radiation, 5.8 l of water and 26.3 kg of metal for each kW | `Fluid.HeatExchangers.Radiators.RadiatorEN442_2` in the library |
| Both | Larger ranges | So that the sizes of this building are accepted |

The fit is to the fans and losses of the case, not to the reference curves. One fan of the case moves 16 m³/s at 800 Pa, 25 m³/s at 680 Pa and 35 m³/s at 100 Pa at full speed. What comes out:

| Air | Both fans, engine | Both fans, case |
|---|---|---|
| At 30% speed | 5.35 m³/s, 856 W | 5.22 m³/s, 785 W |
| 15.0 m³/s | 8.8 kW | 8.6 kW |
| 20.9 m³/s | 19.9 kW | 20.5 kW |
| 25.0 m³/s | 31.9 kW | 32.4 kW |

## What the first comparison changed

The limits did not change after they were written. The description of the building did, in three places where it was not that of the case. Each was found by reading the case again, and none was chosen for a better result:

1. **The ducts** in the unit take about 40 Pa each at full flow, which was not counted. The wheel now has 92 Pa instead of 172 Pa.
2. **The layers of the walls, floor and roof** were in the wrong order, so the insulation was on the inside.
3. **The leaks** were 1.81 kg/s. The case divides by the density of the air where it should multiply, so it has 1.26 kg/s.

| Stage | Period | Room air, average and largest | Heating energy | Heating, hours | Heating, highest hour | Fan energy | Fans, hours | Fans, highest hour |
|---|---|---|---|---|---|---|---|---|
| First comparison | Typical | 0.41 and 1.56 °C | +7.3% | **36.9%** | **+15.5%** | **+24.4%** | **26.4%** | −8.2% |
| | Peak | 0.46 and 1.57 °C | +7.0% | **32.4%** | +11.2% | **+25.1%** | **26.9%** | **+28.5%** |
| 1. Ducts | Typical | 0.41 and 1.55 °C | +8.3% | **36.9%** | **+15.9%** | +5.8% | 9.5% | −9.1% |
| | Peak | 0.46 and 1.57 °C | +8.0% | **32.7%** | +11.7% | +7.2% | 10.1% | +4.3% |
| 2. Layers | Typical | 0.41 and 0.93 °C | +7.2% | 19.9% | +0.3% | As above | As above | As above |
| | Peak | 0.46 and 1.05 °C | **+11.2%** | **20.9%** | +6.7% | As above | As above | As above |
| 3. Leaks | Typical | 0.39 and 1.07 °C | −6.2% | 19.2% | −7.2% | +11.0% | 13.7% | −7.7% |
| | Peak | 0.42 and 1.17 °C | −2.9% | 16.6% | +8.4% | +13.0% | 15.0% | +10.1% |

Values in bold were outside their limit.

## Versions and licences

| What | Version | Licence |
|---|---|---|
| [BOPTEST](https://github.com/ibpsa/project1-boptest) | 0.9.0, commit `9b1610bf7a108826bb3d22c72bffd2d71d7bb0a9` | BSD, revised with 3 clauses, (c) 2018–2024 International Building Performance Simulation Association (IBPSA) and contributors. The full text is in [LICENCE-boptest.txt](LICENCE-boptest.txt) |
| Test case `singlezone_commercial_hydronic` | As in BOPTEST 0.9.0. Its model was compiled with JModelica.org on 2025-02-26 | As BOPTEST, which it is part of. The model is of the building OU44 at the University of Southern Denmark, changed by SINTEF |
| Modelica Buildings Library, which the case is built with | 8.1.0 | BSD type: [LICENCE-modelica-buildings.txt](../ashrae140/LICENCE-modelica-buildings.txt) |
| PyFMI, which BOPTEST runs the case with | 2.14 | LGPL-3.0. Only in the container |

What is in this folder:

| File | From | Licence |
|---|---|---|
| `building/`, `equipment/` | Our own description, with values from the case and the library | Values: BSD, as BOPTEST and the library |
| `reference/`, the results | Calculated by the case | BSD, as BOPTEST |
| `reference/`, the columns `outdoor_air`, `humidity`, `direct_sun` and `diffuse_sun` | The weather of the case: Copenhagen, WMO 061800, International Weather for Energy Calculations (IWEC) | **(c) 2001 American Society of Heating, Refrigerating and Air-Conditioning Engineers (ASHRAE), Atlanta, USA. All rights reserved.** BOPTEST publishes the whole year with this notice and names no other terms for it. Here are only the six weeks that the comparison needs |
| `Dockerfile`, `reference.py`, `run-reference.mjs` | Our own | That of this repository |

Only tests use these files, and nothing here is shipped with the program.

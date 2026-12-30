# Validation

Reference curves for `buildings/one-room`, `buildings/two-rooms` and the cooling in `equipment/`, made with the Modelica Buildings Library and separately from our own engine. The engine is compared with them, and [deviations.md](deviations.md) says how far it is from each.

| Folder or file | Content |
|---|---|
| `modelica/` | The models. `Building.mo` and `TwoRooms.mo` hold the values of the two buildings, and `CoolingEquipment.mo` those of the cooling. The script writes them |
| `reference/` | The curves, as CSV files |
| `deviations.md` | How far the engine is from the curves, and the electrical network from hand calculations. Written by `cargo run --release -p bsim-core --example deviations` |
| `ashrae140/` | Rooms with sun through a year, compared with published ranges and not with curves. [Its own README](ashrae140/README.md) has the inputs and their sources |
| `boptest/` | A whole building with district heating, radiators and an air handling unit, compared with a test case of BOPTEST. [Its own README](boptest/README.md) has the choice, the limits and the licences |
| `refrigeration/` | Published data of propane compressors, of whole propane chillers and of a coil that gathers frost. [Its own README](refrigeration/README.md) has the sources and the limits |
| `run-reference.mjs` | Runs the models and writes the curves |
| `parameters.mjs` | Takes the values from the building files |
| `Dockerfile` | OpenModelica with the library |
| `tests/` | Checks that the curves belong to the building files, and that the program does not need OpenModelica |

## OpenModelica is never shipped

OpenModelica is licensed under the AGPL. It is a tool for developers, used only to create the curves. No part of it, of the Modelica libraries or of the models here is shipped with the program or linked to it, and nothing in `app/`, `core/` or `bms/` may refer to them. Only the CSV files are used outside this folder, by tests.

## Versions

| Part | Version |
|---|---|
| OpenModelica | 1.26.3, the version that release 14.0.0 of the library was tested with |
| Modelica Buildings Library | 14.0.0 |
| Modelica Standard Library | 4.1.0 |

The `Dockerfile` pins the image and both libraries to exact contents.

## Create the curves

You need Node.js 22.12 or later, and Docker running.

| Task | Command |
|---|---|
| Create all curves again | `node validation/run-reference.mjs` |
| Compare with the committed curves, without writing | `node validation/run-reference.mjs --check` |
| Use an installed OpenModelica instead of Docker | add `--local` |
| Test | `node --test validation/tests/*.test.mjs` |

A run takes one to two minutes, after a first run that downloads the image. Both commands print the largest temperature difference from the committed curves. `--check` fails above 0.01 °C.

`--local` needs `omc` on the `PATH` and the library, which you install once in `omc`:

```
updatePackageIndex(); installPackage(Buildings, "14.0.0", exactMatch = true);
```

It has been tested on Linux only.

**After a change in `buildings/one-room` or `buildings/two-rooms`,** in the sizes that every radiator and substation has in `equipment/`, or in the usual sizes of a room cooler, a dry cooler or a buffer tank there, the parameter test fails until you create the curves again and commit them. Then write `deviations.md` again too.

## The curves

### The first slice: `buildings/one-room`

| File | Part | What happens |
|---|---|---|
| `room-no-air.csv` | Room | No air flow for 48 h, from 21 °C in the air and all walls |
| `wheel-stop.csv` | Wheel | Slows down from full speed to a stop |
| `valve-step.csv` | Coil | The valve opens fully, goes to half, and closes |
| `unit-steady-heating.csv` | Unit and room | Steady heating |
| `unit-heating-shut.csv` | Unit and room | The shut-off valve closes for 48 h. Fans and wheel go on |
| `unit-stopped.csv` | Unit and room | The unit stops for 48 h |
| `unit-wheel-stop.csv` | Unit and room | The wheel stops for 6 h. Fans and heating go on |

It is −10 °C outdoors in all of them except `valve-step.csv`, where the coil gets its design air temperature. The unit curves start from steady heating, with the event at 0 s.

Each file starts with lines that begin with `#`: what happens, model, versions and all parameters. Then comes the header, with the unit of each column in brackets. Positions and speeds are the true ones, not the commanded ones, so a comparison can use them as inputs.

#### Room temperature

| | Start | 6 h | 24 h | 48 h | Rough hand calculation at 6 h and 24 h (spec, section 12) |
|---|---|---|---|---|---|
| Steady heating | 21.2 °C | 21.2 °C | 21.2 °C | | 21 °C, 21 °C |
| Heating shut | 21.2 °C | 13.9 °C | 11.7 °C | 9.8 °C | 17 °C, 12 °C |
| Unit stopped | 21.2 °C | 18.3 °C | 17.3 °C | 16.4 °C | 19.5 °C, 17.5 °C |

The room cools faster in the first hours than the hand calculation says. The concrete of the floor and ceiling lies behind insulation, so its heat reaches the room slowly. In steady heating the coil gives 1.64 kW and the supply air is 24.0 °C, as in the hand calculation.

### The heating: `buildings/two-rooms`

An office and a corner office side by side, with a radiator each and a small substation. The corner office has two outside walls and the office one. Heat passes through the wall between them. There is no ventilation, and nobody is there.

| File | Part | What happens |
|---|---|---|
| `radiator-steps.csv` | Radiator | The valve opens fully, goes to half, and closes. The room stays at 21 °C |
| `substation-load-step.csv` | Substation | The water comes back 5 °C colder, so the load doubles |
| `substation-pump-stop.csv` | Substation | The pump stops for 1 h, and the control valve closes |
| `floor-heating-shut.csv` | Whole floor | The valve before the radiators closes for 24 h |
| `floor-pump-stopped.csv` | Whole floor | The pump stops for 6 h |
| `floor-cold-days.csv` | Whole floor | Five days of real weather with sun, 17 to 21 January 2019. The last two are compared: the coldest two days in a row of that year in Stockholm. The three before them give both models the same walls |

It is −10 °C outdoors without sun in all but the last. The valves hold 21 °C in both rooms and 55 °C in the water to the building until the event at 0 s.

#### Room temperature

| | Start | 6 h | 24 h |
|---|---|---|---|
| Heating shut, office | 21.0 °C | 18.3 °C | 16.8 °C |
| Heating shut, corner office | 21.0 °C | 17.3 °C | 15.3 °C |

### The cooling: `equipment/`

Four parts alone, with the sizes that they have when someone takes them from the library. Their flows and temperatures are given.

| File | Part | What happens |
|---|---|---|
| `chilled-beam-steps.csv` | Chilled beam | Less water, less and more supply air, and a colder room. This one has the size of the product in the library, TROX DID 632A |
| `cooling-coil-dry.csv` | Coil of a room cooler | Its water starts, goes to a half and stops, and its fan goes to a half |
| `cooling-coil-humid.csv` | Coil of a room cooler | The same in humid air, so that water settles on it |
| `cold-water-tank-loads.csv` | Cold water tank | The chiller cools it, the building takes some, then as much, and goes on after the chiller has stopped |
| `cold-water-tank-standing.csv` | Cold water tank | It stands still for 48 h in a warmer room |
| `dry-cooler-steps.csv` | Coil of a dry cooler | Less air, less brine, and a mild day |

The refrigerant circuit has no curves. [refrigeration/](refrigeration/README.md) compares it with published data.

## The limits

The limits for the first slice are in `core/tests/common/deviations.rs`. Those for the heating were chosen on 2026-12-24 **before the engine was compared with any of these curves,** and were committed first. They follow from what is known to differ between the two models.

| Part | Value | Limit | Why |
|---|---|---|---|
| Radiator | Water back, and its water on average | 0.5 °C | Same equations. The library counts 500 J/(kg·K) for the metal and the engine 460, so it is 3% slower. That can be 0.4 °C while it warms up by 34 °C |
| Substation, load step | Water to the building and to the network | 0.5 °C | The engine lets the heat transfer follow the flow to the power 0.7, and this model 0.8. At half load that makes about 7% in the heat transfer, or 0.35 °C in the water to the network |
| Substation, pump stopped | Everything in the exchanger on average, and the water to the network | 0.5 °C | The heat that came in before the valve was shut must be the same |
| Substation, pump stopped | Water to the building | 5 °C | How still water passes heat on is an assumption in both: 5% of full flow in the engine, 7.6% in the library. The water rises by 30 °C within a minute, and at those two rates the curves are up to 4.6 °C apart on the way. The library also lets heat creep along the plates, which takes away 3.7 °C in the hour after |
| Whole floor, heating shut or pump stopped | Air in both rooms | 0.5 °C | The spec asks this of a room with the heating off |
| Whole floor, two cold days | Air in both rooms | 1.5 °C | 0.5 °C as above, and 1 °C for the sun. The sun warms the office by up to 11 °C on these days. The engine spreads the light of the sky evenly, and leaves out the sun on walls and frames, so in ASHRAE 140 it gets up to a tenth less from the sun than other programs |

Those for the cooling were chosen on 2026-12-30, also **before the first comparison:**

| Part | Value | Limit | Why |
|---|---|---|---|
| Chilled beam, settled | Water back | 0.5 °C | The reference has the table of a maker for the water, for the supply air and for the temperature. The engine has assumptions for all three |
| Cooling coil in dry air, dry cooler | Air and water that leave | 0.5 °C | The same equations as the heating coil, with the temperatures the other way round |
| Cooling coil in humid air | Air and water that leave | 1.0 °C | The engine leaves out the water that settles on it. In the library that warms the water and the air by up to 0.6 °C |
| Cold water tank | Top, bottom and mean | 0.5 °C | Both have ten layers |

The limits for the refrigeration are in [refrigeration/README.md](refrigeration/README.md#the-limits).

### What the first comparison changed

Six values broke their limit. Each cause but that of the tank was tried out with a temporary change in the engine, which is not in the repository.

| Value | First comparison | Cause | What was done |
|---|---|---|---|
| Radiator, water back | 1.04 °C | The 3% more heat in the metal. While the water warms up fastest that is 1 °C, not the 0.4 °C expected above. With the same heat in the metal it is 0.05 °C | The radiator in the comparison holds as much heat as that of the library. The limit stays |
| Radiator, water on average | 0.53 °C | The same. Then 0.02 °C | The same |
| Substation, pump stopped, water to the network | 0.96 °C | 0.4 °C from the start: 40 parts pass a little less heat than the exchanger is built for. The rest is heat that creeps along the plates, which was not thought of for the cold end | Limit 1.0 °C |
| Substation, pump stopped, exchanger on average | 0.58 °C | The same start, and a shut valve that leaks 0.01% in the library | Limit 1.0 °C |
| Cold water tank standing still, top | 0.63 °C | In the library the top layer also loses heat through the lid. In the engine each layer loses the same. A calculation of its own with the lids gives the 16.74 °C of the library after 48 h, and without them the 16.11 °C of the engine | Limit 1.0 °C |
| Whole floor, two cold days, office | 1.92 °C | The sky around the sun. It gives the office 8% more heat at noon, on each of the days, and the room keeps it into the evening. With such a sky in the engine it is 0.86 °C | Limit 2.0 °C, until the engine has that sky |

The valves are where the curve says, and nothing corrects a room that drifts away. A mistake in the heat of a radiator therefore shows in the room.

## The models

All of the library models that were tried run in OpenModelica, so no replacement was needed. One detail had to be written differently: OpenModelica 1.26.3 creates faulty code when a list of layers gets its values as whole columns, so `Room.mo` builds the layers one at a time.

| Part | Library model |
|---|---|
| Room | `ThermalZones.Detailed.MixedAir` |
| Wheel | `Fluid.HeatExchangers.ThermalWheels.Sensible.SpeedControlled` |
| Coil | `Fluid.HeatExchangers.DryCoilCounterFlow` |
| Valves | `Fluid.Actuators.Valves.TwoWayEqualPercentage` and `TwoWayLinear` |
| Supply air temperature control | `Controls.Continuous.LimPID` |
| Radiator | `Fluid.HeatExchangers.Radiators.RadiatorEN442_2` |
| Heat exchanger of the substation | `Fluid.HeatExchangers.DryCoilCounterFlow`, with water on both sides |
| Pump | `Fluid.Movers.SpeedControlled_y` |
| Chilled beam | `Fluid.HeatExchangers.ActiveBeams.Cooling`, with its data for TROX DID 632A |
| Coil of a room cooler | `Fluid.HeatExchangers.WetCoilCounterFlow` |
| Coil of a dry cooler | `Fluid.HeatExchangers.DryCoilCounterFlow` |
| Cold water tank | `Fluid.Storage.Stratified` |
| Where the sun stands, and what gets through the glass | `BoundaryConditions.SolarGeometry`, and the windows of `MixedAir` |

`MixedAir` calculates the heat through every wall layer and the radiation between all surfaces. It is more detailed than our engine, which follows VDI 6007 (`ThermalZones.ReducedOrder` in the library) with more stores in each wall, so the curves also test what the engine leaves out.

### What the building files do not say

These values are choices. The first one matters most.

| Value | Used | Why |
|---|---|---|
| **Convection indoors** | Follows the temperature difference | The library default. A fixed 3 W/(m²·K) instead makes the room 1.2 °C warmer after 6 h with the heating shut, and 0.7 °C warmer with the unit stopped. **An engine with fixed coefficients can therefore miss a limit of 0.5 °C without any other fault** |
| Convection outdoors | 20 W/(m²·K) | ISO 6946 at 4 m/s |
| Sky and sun | Sky as warm as the air, no sun | Neither is in the first slice |
| Heat radiation of walls | Emissivity 0.9 | Library default |
| Window frame | 1.84 W/(m²·K) between its surfaces | The building file gives 1.4 W/(m²·K) from air to air. The surface resistances of ISO 6946 are taken off, since the model adds its own |
| Window gas | Argon and air mixed by share | The library only has pure gases |
| Air | Dry, 1.2 kg/m³ at all temperatures | Library medium. 150 l/s is then 0.18 kg/s |
| Wheel with 75% of the flow | 84% efficiency | The same wheel, as a counterflow exchanger. Every curve runs at full flow or none |
| Coil metal | Copper, 385 J/(kg·K) | The building file gives only the mass |
| Heat transfer in the coil | 60% of the resistance on the air side | Library default |
| Water pressure | 5 kPa over the control valve, 5 kPa over coil and pipes, 0.5 kPa over the shut-off valve | Assumption |
| Travel time | Control valve 120 s, shut-off valve 30 s, fans and wheel 60 s | Library default for the control valve, otherwise assumptions |

The finished curves do not depend on how the temperature control is tuned: in each of them the valve is settled, fully open or closed, apart from the first minutes after the wheel stops.

### Limits

- **Floor, ceiling and inner walls** face a space with the same temperature. The model therefore has one floor slab, whose underside is the ceiling, and half the inner walls, with this room on both sides. This only works because the ceiling is the floor seen from below and the inner walls are the same from both sides. `parameters.mjs` refuses a building where that is not so.
- **The wheel stores no heat** in the library model. `wheel-stop.csv` proves the efficiency at each speed, not the delay of the matrix. Its efficiency at part speed is the ASHRAE curve in the library.
- **The coil gives 3.96 kW** at its design point instead of 4 kW, because it is divided into 40 parts.
- **Fans** are an ideal air flow. The models leave out the fan pressures in the building files, so there is no fan heat. In our engine the supply fan adds about 0.5 °C.
- **The electronics of the equipment** give no heat in the models. In our engine a room unit gives 1 W to its room. That is left out of the comparison, and is about 0.01 °C.
- **Ducts and pipes** lose no heat and hold no water.
- **Frost protection** is not included.
- **`unit-stopped.csv` has no temperatures from inside the unit.** Air and water stand still there, and the model has no heat loss through the casing.
- **A finer division of the walls** (2.5 times) moves the room temperature by less than 0.05 °C at 1, 6, 24 and 48 h.

### The heating

What the building files do not say, or what is left out. The rest is as above.

| Value | Used | Why |
|---|---|---|
| **Panes in the sun** | 83% through the outer one and 61.6% through each coated one. The outer reflects 8%, the coated ones 22% outwards and 18% inwards | The building file has only the g-value of the window, 0.5. These give 0.50 with the method of EN 410. Other panes with the same g-value would share the heat differently between glass and room |
| Sky | As warm as the air | The weather file does not say how cloudy it is |
| Sun on walls and frames | They take up 50% | Library default. The engine leaves this out |
| Light from the sky | Brighter around the sun (Perez) | The library has only this. The engine spreads it evenly |
| Weather between the hours | A smooth curve, the same one as in the engine | It is an input, and not what is tested |
| Plates of the exchanger | Heat transfer follows the flow to the power 0.8, on both sides | Default of the plate heat exchanger in the library, which itself has no mass and so cannot be used for a pump that stops |
| Elements | 10 in a radiator, as in the engine, and 40 in the exchanger | How sharp the front of warm water is in a radiator depends on this number, and no number is right |
| Metal of a radiator | 500 J/(kg·K) | Fixed in the library |
| Travel time | Radiator valve 180 s, control valve 60 s, shut-off valve 30 s, pump 10 s | As in `equipment/`, but for the shut-off valve, which is an assumption |

- **Pipes** lose no heat and hold no water.
- **The pump gives no heat to the water.** In the engine that is about 2 W.
- **With the pump stopped,** warm water does not rise by itself through the pipes. The engine leaves that out too.
- **The control valves are tuned to be calm,** and not as in the engine. Only where they are counts, and the engine gets that from the curve.

### The cooling

| Value | Used | Why |
|---|---|---|
| Coils | Counterflow in 40 parts, with 60% of the resistance on the side of the air | As for the heating coil. A real one lies between counterflow and crossflow |
| Brine | Water | The engine counts it as water too |
| Layers of the tank | 10 | As in the engine. How sharp the line between warm and cold water is depends on this number, and no number is right |
| Insulation of the tank | Loses 3 W/K over sides, top and bottom together | As in the equipment file. In the library the top and the bottom layer lose more than the others |
| Supply air of the beam | From 71% to 129% | What the data sheet covers. How much a beam cools without any supply air is **not checked** |

## Licence of the library

The Modelica Buildings Library is under a BSD-type licence. The models here use it and do not copy from it.

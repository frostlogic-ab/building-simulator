# Validation

Reference curves for `buildings/one-room`, made with the Modelica Buildings Library and separately from our own engine. The engine is compared with them, and [deviations.md](deviations.md) says how far it is from each.

| Folder or file | Content |
|---|---|
| `modelica/` | The models. `Building.mo` holds the building values and is written by the script |
| `reference/` | The curves, as CSV files |
| `deviations.md` | How far the engine is from the curves, and the electrical network from hand calculations. Written by `cargo run -p bsim-core --example deviations` |
| `ashrae140/` | Rooms with sun through a year, compared with published ranges and not with curves. [Its own README](ashrae140/README.md) has the inputs and their sources |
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

A run takes under a minute, after a first run that downloads the image. Both commands print the largest temperature difference from the committed curves. `--check` fails above 0.01 °C.

`--local` needs `omc` on the `PATH` and the library, which you install once in `omc`:

```
updatePackageIndex(); installPackage(Buildings, "14.0.0", exactMatch = true);
```

It has been tested on Linux only.

**After a change in `buildings/one-room`,** the parameter test fails until you create the curves again and commit them. Then write `deviations.md` again too.

## The curves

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

### Room temperature

| | Start | 6 h | 24 h | 48 h | Rough hand calculation at 6 h and 24 h (spec, section 12) |
|---|---|---|---|---|---|
| Steady heating | 21.2 °C | 21.2 °C | 21.2 °C | | 21 °C, 21 °C |
| Heating shut | 21.2 °C | 13.9 °C | 11.7 °C | 9.8 °C | 17 °C, 12 °C |
| Unit stopped | 21.2 °C | 18.3 °C | 17.3 °C | 16.4 °C | 19.5 °C, 17.5 °C |

The room cools faster in the first hours than the hand calculation says. The concrete of the floor and ceiling lies behind insulation, so its heat reaches the room slowly. In steady heating the coil gives 1.64 kW and the supply air is 24.0 °C, as in the hand calculation.

## The models

All of the library models that were tried run in OpenModelica, so no replacement was needed. One detail had to be written differently: OpenModelica 1.26.3 creates faulty code when a list of layers gets its values as whole columns, so `Room.mo` builds the layers one at a time.

| Part | Library model |
|---|---|
| Room | `ThermalZones.Detailed.MixedAir` |
| Wheel | `Fluid.HeatExchangers.ThermalWheels.Sensible.SpeedControlled` |
| Coil | `Fluid.HeatExchangers.DryCoilCounterFlow` |
| Valves | `Fluid.Actuators.Valves.TwoWayEqualPercentage` and `TwoWayLinear` |
| Supply air temperature control | `Controls.Continuous.LimPID` |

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
- **Ducts and pipes** lose no heat and hold no water.
- **Frost protection** is not included.
- **`unit-stopped.csv` has no temperatures from inside the unit.** Air and water stand still there, and the model has no heat loss through the casing.
- **A finer division of the walls** (2.5 times) moves the room temperature by less than 0.05 °C at 1, 6, 24 and 48 h.

## Licence of the library

The Modelica Buildings Library is under a BSD-type licence. The models here use it and do not copy from it.

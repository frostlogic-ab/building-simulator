# ASHRAE 140

Rooms with sun through a whole year, compared with what other programs calculate for the same rooms. The results are in [deviations.md](../deviations.md#rooms-with-sun-ashrae-140). `core/tests/ashrae140.rs` runs the cases:

```
cargo test -p bsim-core --release --test ashrae140 -- --include-ignored
```

| Case | Walls and floor | Heating and cooling |
|---|---|---|
| 600 | Light | Holds 20 to 27 °C |
| 900 | Heavy | Holds 20 to 27 °C |
| 600FF | Light | None |
| 900FF | Heavy | None |

## Sources and licences

Everything comes from the [Modelica Buildings Library](https://github.com/lbl-srg/modelica-buildings/tree/v14.0.0), release 14.0.0. **Its licence is of BSD type** and is in [LICENCE-modelica-buildings.txt](LICENCE-modelica-buildings.txt). The standard itself was not used, and no text or table is copied from it.

In the table, `BESTEST` stands for `Buildings/ThermalZones/Detailed/Validation/BESTEST` in the library.

| File | Made from | Licence |
|---|---|---|
| `case-600/` | Our own files, with the values in `BESTEST/Cases6xx/Case600FF.mo`, `BESTEST/Data/Glass600.mo` and `Win600.mo` | Values: BSD type, as the library |
| `case-900/` | The same, with walls and floor from `BESTEST/Data/ExteriorWallCase900.mo` and `FloorCase900.mo` | Values: BSD type, as the library |
| `denver.csv` | `Buildings/Resources/weatherdata/USA_CO_Denver.Intl.AP.725650_TMY3.mos`, with `make-weather.mjs` | BSD type, as the library. The library has it from the National Renewable Energy Laboratory (NREL), a typical year (TMY3) for station 725650. Terms of NREL itself were not found in the library |
| `ranges.json` | `Buildings/Resources/src/ThermalZones/Detailed/Validation/BESTEST/ASHRAE140_data.dat`. The library names the supplemental files of ANSI/ASHRAE Standard 140-2023 and its Addendum b as its sources | BSD type, as the library. Only the ends of the ranges of our four cases are here |
| `make-weather.mjs` | Our own | That of this repository |

They are used only by tests, and nothing here is shipped with the program.

## What the test adds to the building folders

The heating and cooling of the cases is ideal: it gives exactly the power that keeps the air within its limits. No real equipment does that, so it is in `core/tests/common/ashrae140.rs` and not in the program. The test also adds:

| What | Value | Source |
|---|---|---|
| Heat from equipment | 80 W to the air and 120 W as radiation, all the time | `Case600FF.mo` |
| Outdoor air that leaks in | 0.414 room volumes an hour, at the density of 1.2 kg/m³ that the engine uses | `Case600FF.mo`. It is half a volume an hour of the thinner air in Denver |
| Settling | 60 days before the year begins | Our choice |

Each result is the mean of an hour on the clocks of the case, or the sum or mean of the year.

## How the inputs differ from the library

- **The clocks are half an hour ahead of Mountain Standard Time.** In the weather file, the sun of a row is the mean of the hour before it, so it belongs to half an hour earlier. The engine reads each value as that of the full hour. With these clocks, sun and time fit together. The temperature, humidity and wind are then halfway between two rows.
- **The year is 2017.** The weather is put together from months of different years, and any year without a 29 February gives nearly the same sun.
- **The insulation under the floor has a little heat of its own,** 100 J/(m²·K), because a building file cannot have a layer without any. In the library it has none.
- **The floor faces the outdoor air,** as in the library.
- **The g-value of the window is 0.76.** The library calculates the sun through each pane, and the engine needs one number. It follows from EN 410 and the glass in `Glass600.mo`: 0.70 gets straight through. The panes take up 0.10 and 0.08, of which 0.06 goes on into the room.

## Other cases

To add a case, make its folder here, add it to `CASES` in `core/tests/common/ashrae140.rs` and its ranges to `ranges.json`. Then write [deviations.md](../deviations.md) again with `cargo run --release -p bsim-core --example deviations`.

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

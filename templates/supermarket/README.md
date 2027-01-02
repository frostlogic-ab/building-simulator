# The supermarket

A supermarket in Stockholm of 3,003 m²: one open hall with the entrance and the checkouts, the shop floor and the cold aisle, and behind it the cold rooms, the bakery, the storage and the machines. This page says how it follows the measured store of the spec, how its large units were sized, and what is still simple. [templates/README.md](../README.md) describes the rooms and the systems.

Each number in `equipment.json` has its own source.

## Compared with the spec

Section 4 of the spec describes a real store that has been measured. `core/tests/supermarket.rs` checks this table.

| | The spec | This template |
|---|---|---|
| **Whole building** | 3,000 m² | 3,003 m² |
| **For customers** | 2,100 m² | 2,101 m² |
| **Cooling of chilled goods** | 130 kW | 130.0 kW: 110 in 22 tall cabinets, 8 in the deli counter, and 12 in two cold rooms |
| **Cooling of frozen goods** | 25 kW | 24.9 kW: 9 in six islands, 9.9 in five tall freezers, and 6 in the freezer room |
| **Controllers of cabinets and coolers** | About 40 | 40, and 3 of plug-in cabinets |
| **Outdoor air** | 1.5 l/s per m², every day 08–22 | The same in the hall, the bakery and the staff room |
| **Lighting when open** | 15 W/m² | The same in the hall |

The cooling is what the coils are built for. What they give follows from the calculation, and is much less on a normal day.

## How the large units were sized

| Unit | Size | Sized for |
|---|---|---|
| **Compressor rack**, `cr-1` | Four compressors for chilled goods and three for frozen goods | 130 and 25 kW: the plant of [the trial](../../docs/trials/co2-trial.md), as it is in the library |
| **Its refrigerant** | 200 kg, and a receiver of 300 l | The trial has 120 kg and 250 l. The liquid pipes to 40 cabinets and coolers are 1,470 m together, and hold about 75 l |
| **Roof cooler**, `gc-1` | 200 kW, 27,800 l/s | As in the trial |
| **Air handling unit**, `ahu-1` | 3,657 l/s | 1.5 l/s for each m² of the hall, the bakery and the staff room, and 0.5 l/s in the goods reception |
| **Radiators**, 31 | 121 kW at 55/45 °C | The rooms at −13.3 °C, what the cabinets take from the hall, and to warm it up again after a night at 2 °C less |
| **District heating substation**, `substation-1` | 150 kW | The radiators, and the coil of the air handling unit, which needs less than half of its 73 kW |
| **Main switchboard**, `main-board-1` | 400 A | The compressor rack with the rest of the store |

In the week of each saved moment, without the BMS, the largest values were:

| | Winter, down to −9 °C | Summer, up to 31 °C |
|---|---|---|
| Electricity of the store | 69 kW, 108 A | 95 kW, 151 A |
| Pressure after the compressors | 53 bar | 97 bar |
| Pressure of the chilled side | 29.7 bar | 27.5 bar |
| Pressure of the frozen side | 15.0 bar | 14.8 bar |
| Heat from the substation | 27 kW | 7 kW |

## With boreholes

The measured store cools its refrigerant further with boreholes, and the paper calculates that this lowers what the plant uses in a year by 14%. The option **Borehole cooling** gives a copy the same. It is off at first, so the template has no boreholes.

It adds `bf-1`, a `borehole-field` beside the compressor rack, between the two ports for extra cooling on `cr-1`. Its pump moves brine through ten boreholes of 200 m while the refrigerant is warmer than the rock. The sizes and where they come from are in `template.json`.

`core/tests/borehole.rs` has what it does:

- **On a day at 28 °C, the plant uses 19% less electricity** for the same cooling, once it has settled.
- **The rooms and the goods stay within their limits** through a hot day in July, and the rock gets 0.3 K warmer.
- **The rock gets as warm as in a published solution,** within 5%. `core/src/physics/borehole.rs` names it.

A whole year with and without boreholes has not been compared yet.

## What is still simple

- **No air moves between the entrance and the rest of the hall.** The entrance is therefore warmer than the rest on a summer day: up to 37 °C at the end of the hot week of the summer moment, with 31 °C outdoors. Its limits in `template.json` are wider for that.
- **Only the cabinets cool the store.** On the hottest afternoon of that week, the shop floor reaches 28 °C.
- **The doors of the entrance let no outdoor air in,** so the air of the store is dry in winter, and the cabinets get less frost than in a real store.
- **The ovens, the grill and the extract hood** are not there, and the signs and the car park use no electricity: group 8 of the main switchboard is spare.
- **The heat of the refrigeration** goes out on the roof. The ports for heat recovery on `cr-1` are shut.
- **The BMS does not plan the defrosts.** Each cabinet has a slightly different interval, so that few of them defrost at the same time. The two cabinets without doors defrost every 4 hours, and those with doors every 6: with 6 hours, frost stopped the air of the open ones on a hot and humid evening, and they gave an alarm.
- **The Modbus gateway answers at once.** A real one needs about 30 ms for each request on its serial line. The building stands still while the BMS reads, so with 43 devices it would run slower than real time.

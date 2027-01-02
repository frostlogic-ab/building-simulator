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
| **Outdoor air** | 1.5 l/s per m², every day 08–22 | Sized for the same in the hall, the bakery and the staff room. The dampers give as much of it as the people need |
| **Lighting when open** | 15 W/m² | The same in the hall |

The cooling is what the coils are built for. What they give follows from the calculation, and is much less on a normal day.

## How the large units were sized

| Unit | Size | Sized for |
|---|---|---|
| **Compressor rack**, `cr-1` | Four compressors for chilled goods and three for frozen goods | 130 and 25 kW: the plant of [the trial](../../docs/trials/co2-trial.md), as it is in the library |
| **Its refrigerant** | 200 kg, and a receiver of 300 l | The trial has 120 kg and 250 l. The liquid pipes to 40 cabinets and coolers are 1,470 m together, and hold about 75 l |
| **Roof cooler**, `gc-1` | 200 kW, 27,800 l/s | As in the trial |
| **Air handling unit**, `ahu-1` | 3,657 l/s | 1.5 l/s for each m² of the hall, the bakery and the staff room, and 0.5 l/s in the goods reception |
| **Its heating coil** | 60 kW with water of 40 °C that comes back at 25 | Water that recovered heat can give. With all the air at −13.3 °C it needs 20 kW |
| **Ducts of cloth**, `cloth-duct-1` and `-2` | 10 m with 648 l/s, and 42 m with 2,504 l/s | 1.5 l/s for each m² of the entrance, and of the shop floor with the cold aisle. 80 Pa press the air out |
| **Doors and air curtain**, `entrance-1` | 2.5 × 2.2 m, 900 l/s and 13 kW | 212 customers in an hour. The heat is about what the outdoor air takes that still gets in at −10 °C |
| **Radiators**, 31 | 121 kW at 55/45 °C | The rooms at −13.3 °C, what the cabinets take from the hall, and to warm it up again after a night at 2 °C less |
| **District heating substation**, `substation-1` | 150 kW | The radiators, the coil of the air handling unit, which needs 20 of its 60 kW, and the air curtain |
| **Main switchboard**, `main-board-1` | 400 A | The compressor rack with the rest of the store |

In the week of each saved moment, without the BMS, the largest values were:

| | Winter, down to −9 °C | Summer, up to 31 °C |
|---|---|---|
| Electricity of the store | 74 kW, 118 A | 105 kW, 168 A |
| Pressure after the compressors | 54 bar | 99 bar |
| Pressure of the chilled side, for a minute at a time | 32.9 bar | 30.9 bar |
| Pressure of the frozen side | 17.8 bar | 18.5 bar |
| Heat from the substation | 30 kW | 32 kW, for a few minutes |

## The air of the store

`core/tests/entrance.rs` checks these numbers, which are from the store when it is open.

| | Here | Compared with |
|---|---|---|
| **Outdoor air through the doors,** at −7 °C and 430 passages in an hour | 310 l/s, and 780 without the air curtain | The air curtain holds back 60%. The ASHRAE Handbook gives 60 to 80% |
| **Frost in the cabinets** | 0.9 kg in an hour on a day in January, and 6.7 on one in July | – |
| **The cold aisle** | 0.8 K cooler than the rest of the hall. 2.2 K when all doors of its cabinets stand open | At open cabinets: 2 K or more (Lindberg, 2009), and 6.5 K in the coldest aisle of a British survey |

Those sources were read as quotations, not in the originals.

### Less heat for the ventilation than in the measured store

On very cold hours, the measured store uses **45 to 80 kW** to heat its ventilation. Here it is **11 kW** at −13.3 °C: 4 in the air handling unit and 8 in the air curtain. When all dampers ask for all the air of the spec, it is **29 kW**.

- **The wheel recovers more.** All the air from −13.3 to 19 °C takes about 140 kW. With 45 to 80 kW, a store with as much air would recover only 43 to 68% of it. The wheel here is built for 80%, as in the office.
- **The dampers save air.** They follow the CO₂, and the people in the store need about half of what the unit can give.
- **The ventilation does not heat the store here.** In the measured store, 68% of the recovered heat goes to the ventilation, so that it also warms the rooms. Here its air comes in at 19 °C, and the radiators do the rest.

## With boreholes

The measured store cools its refrigerant further with boreholes, and the paper calculates that this lowers what the plant uses in a year by 14%. The option **Borehole cooling** gives a copy the same. It is off at first, so the template has no boreholes.

It adds `bf-1`, a `borehole-field` beside the compressor rack, between the two ports for extra cooling on `cr-1`. Its pump moves brine through ten boreholes of 200 m while the refrigerant is warmer than the rock. The sizes and where they come from are in `template.json`.

`core/tests/borehole.rs` has what it does:

- **On a day at 28 °C, the plant uses 19% less electricity** for the same cooling, once it has settled.
- **The rooms and the goods stay within their limits** through a hot day in July, and the rock gets 0.3 K warmer.
- **The rock gets as warm as in a published solution,** within 5%. `core/src/physics/borehole.rs` names it.

A whole year with and without boreholes has not been compared yet.

## What is still simple

- **Only the cabinets cool the store.** On the hottest afternoon of that week, the shop floor reaches 30.7 °C, and the entrance 31.4 °C: as warm as it is outdoors. The parts of the hall share their heat. When no air moved between them, the shop floor got to 28 °C and the entrance to 37.
- **The doors know no wind direction** and have no second pair behind them. The ventilation takes as much air out as it brings in, so it neither presses air out through the doors nor sucks any in.
- **The ovens, the grill and the extract hood** are not there, and the signs and the car park use no electricity: group 8 of the main switchboard is spare.
- **The heat of the refrigeration** goes out on the roof. The ports for heat recovery on `cr-1` are shut.
- **The coil of the air handling unit gets the heating water of the radiators** until the refrigeration gives its milder heat.
- **The BMS does not plan the defrosts.** Each cabinet has a slightly different interval, so that few of them defrost at the same time. The two cabinets without doors defrost every 3 hours, and those with doors every 6. With 4 hours, one of the open ones gave an alarm on a hot and humid evening: outdoor air comes in at the entrance now, and its moisture became so much frost that it stopped the air of the cabinet.
- **The Modbus gateway answers at once.** A real one needs about 30 ms for each request on its serial line. The building stands still while the BMS reads, so with 43 devices it would run slower than real time.

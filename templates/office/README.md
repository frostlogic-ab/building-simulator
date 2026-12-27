# The office

An office in Stockholm with three floors, a basement and a fan room on the roof: 17 rooms and 1,524 m². This page says how its large units were sized, how much energy it uses in a year, and what its options do. [templates/README.md](../README.md) describes the rooms and the systems.

All results are from the simulation, with the BMS, made on 2026-12-27 with the weather of Stockholm in 2019. Each number in `equipment.json` has its own source.

## How the large units were sized

| Unit | Size | Sized for | The most that it gave |
|---|---|---|---|
| **Radiators**, 33 | 33 kW at 55/45 °C | The rooms at −13.3 °C, and to warm them up again after a night at 2 °C less | |
| **Air handling unit**, `ahu-1` | 1,444 l/s, fans of 340 and 300 Pa | 1.5 l/s for each of the 938 m² where people work, cook and eat, and 0.35 l/s per m² for the district heating room | 1,010 l/s |
| **Its heating coil** | 29 kW | 1,444 l/s from 5 to 22 °C. The heat wheel takes back 80% and reaches 14 °C at −13.3 °C, so this has a margin for a wheel that recovers less | 0 kW: the wheel was enough |
| **District heating substation**, `substation-1` | 60 kW, 1.45 l/s | The radiators and the coil together, 62 kW. The coil needs less than half of its power at −13.3 °C | 13 kW in an hour, with the hot water |
| **Hot water station**, `hot-water-station-1` | 56 kW | 0.3 l/s from 10 to 55 °C: a kitchen tap and four basins at the same time | |
| **Chiller**, `chiller-1` | 40 kW | What the whole building needs at the same time in the heat of July 2019 | 38 kW |
| **Cold water pump**, `cold-water-pump-1` | 4.2 l/s, 60 kPa | All 15 chilled beams and the server room at full power at the same time: 53 kW between 17.5 and 14.5 °C. The beams of a room can so get all their water while others need less | 4.5 l/s |
| **Dry cooler**, `dry-cooler-1` | 65 kW | 40 kW of cooling and 14 kW of electricity, and 20% more, so that the propane condenses below 50 °C | 14.1 bar above the air pressure, which is about 44 °C |
| **Refrigeration plant**, `refrigeration-plant-1` | 7.5 and 14 m³/h | 3 kW at −10 °C for the cold room, and 2.5 kW at −30 °C for the freezer room: about twice what they need on a normal day | |
| **Server room cooler**, `room-cooler-1` | 8 kW | Servers of 6.2 kW, and a quarter more for the fans, the lamps and the sun | |
| **Main switchboard**, `main-board-1` | 100 A | Up to 65 kW | 52 A and 32 kW |

- **"The most that it gave"** is from two weeks of 2019 with real weather: 21 to 27 January, with −9.1 °C at the coldest, and 22 to 28 July, with 31.3 °C at the warmest. The ones without a number were not measured on their own.
- **The heating is large for these weeks.** It is made for −13.3 °C without any help. In a normal week people, lamps, computers and the sun give most of the heat. When a kitchen tap is open, the substation gives up to 67 kW for a moment.
- **The chiller is larger than in the linked design,** which has 26 kW, because the beams are longer and there are more of them.

## Energy in a year

| | The office, per m² and year | Swedish offices, per m² and year |
|---|---|---|
| **Heat, with hot water** | **About 15 kWh** | 88.6 kWh, or 96 kWh in those with only district heating |
| **Electricity, without heating** | **About 96 kWh** | 44.0 kWh |
| District cooling | None | 2.5 kWh |
| **Total** | **About 111 kWh** | 135.1 kWh |

**The source for Swedish offices** is Energimyndigheten, *Detaljerad energistatistik för kontor – En del av den tredje undersökningen av statistik i lokaler (STIL3)*, ER 2025:25, ISBN 978-91-7993-246-6. It measured 100 offices in 40 municipalities in 2023 and 2024, and gives weighted means per m² that is heated to at least 10 °C (Atemp). The 96 kWh are in its footnote 9, for 36 offices. The office here is counted in the same way, over all of its 1,524 m². That includes the 82 m² of the cold room and the freezer room, which would not count in Atemp. Without them, each number is 6% higher.

### How it was worked out

Six weeks were run with the BMS, each from Monday to Sunday after three days to get going. Each stands for two months, and has about their mean temperature.

| Week in 2019 | Stands for | Outdoors, mean | Heat, with hot water | Electricity |
|---|---|---|---|---|
| 4 February | January and February | 0.1 °C | 492 kWh | 2,670 kWh |
| 18 March | March and April | 4.7 °C | 294 kWh | 2,723 kWh |
| 20 May | May and June | 14.6 °C | 171 kWh | 2,984 kWh |
| 15 July | July and August | 17.6 °C | 169 kWh | 3,030 kWh |
| 23 September | September and October | 10.6 °C | 204 kWh | 2,790 kWh |
| 9 December | November and December | 3.0 °C | 362 kWh | 2,671 kWh |
| **The whole year** | | **8.5 °C** | **14,600 kWh** | **146,700 kWh** |

- **5 kWh/m² of the heat were added by hand.** The weeks alone give 9.6 kWh/m². In them the ground around the basement still is as warm as the rooms, and it takes years to cool down. Later the basement loses about 123 W/K × 7 K the whole year, or 4.9 kWh/m². Part of that comes from the pipes and the machines there, so this is the highest that it can be.
- **It is an estimate.** Six weeks do not have the coldest days or holidays, and another year has other weather.

### Why it needs so much less heat

- **It has the walls and windows of a very good new building.** 0.19 W/(m²·K) through the walls, 0.10 through the roof, and glass with 0.6. The statistics are for offices of every age. What passes through them above the ground is about 25 kWh/m² in a year.
- **The heat wheel takes back 80%.** The air alone would need about 28 kWh/m² without it. The heating coil was not needed even in the coldest week.
- **Lamps, computers and people give more than the building loses at most times.** They leave about 45 kWh/m² in the rooms in a year.
- **Some losses are not in the program.** No air leaks in through gaps and outside doors, windows have no frame, and corners and slabs do not lead heat outdoors. A real building of this kind needs more heat for that.

### Why it uses so much more electricity

| Use | The office | Swedish offices |
|---|---|---|
| Servers, with the fan of their cooler | 39.3 kWh/m² | 5.7 kWh/m² for computers and data rooms |
| Lamps, sockets and controls in the rooms | 34.5 kWh/m² | 9.8 kWh/m² for lighting |
| Chiller | 8.9 kWh/m² | 2.9 kWh/m² |
| Compressors of the cold room and the freezer room | 2.9 kWh/m² | |
| Fans of the ventilation | 1.3 kWh/m² | 13.2 kWh/m² |
| The rest: pumps, dry cooler, and the fans and defrosts of the cold rooms | 9.4 kWh/m² | 12.4 kWh/m² for all other uses |

- **The servers are the main reason.** The linked design has 6.2 kW, day and night, which is much for 48 people. Their heat is also up to 63% of what the chiller takes away. Without them and that part of the chiller, the building uses about 51 kWh/m², close to the mean of 44.
- **It has a kitchen, a cold room and a freezer room.** Together with their fans and defrosts, the cold rooms are part of the rest in the table.
- **Lamps and computers follow older numbers:** 12.5 W/m² while people are there and 3.2 W/m² at other times, from Sveby (2010). The statistics are from 2023 and 2024.
- **The fans use very little.** The air handling unit needs only 0.8 kW for each m³/s, brings each room no more air than it needs, and stands still at night and on weekends. The kitchen has no hood with a fan of its own.

## What the options do

`core/tests/office_options.rs` tests that each option changes what it says. These runs with the BMS are the hardest weeks for the two ends of each option. Every room must stay within the limits of `normal_temperatures` in `template.json`.

| Option | Week in 2019 | Within the limits |
|---|---|---|
| None | 21 to 27 January, and 22 to 28 July | Yes |
| Opening hours from 05:00 to 23:00 | 22 to 26 July | Yes: 25.9 °C at most in the rooms where people work |
| Better insulation | 22 to 26 July | Yes: 25.8 °C at most in the same rooms |
| Less insulation and 7 people | 21 to 27 January | Yes |
| Less insulation and 60 people | 21 to 27 January | Yes |
| 55 people | 22 to 26 July | Yes: 25.9 °C at most |

**More than 55 people cannot be chosen,** because it gets too warm in a July like that of 2019. The meeting room is a little above 26 °C for an hour with 60 people, and gets to 26.4 °C with 80. With 100 the meeting room gets to 35 °C: the air is then so damp that the room unit shuts the chilled beam, because water would settle on it.

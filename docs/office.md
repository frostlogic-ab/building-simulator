# The office, from end to end

The office is the first template: an office building in Stockholm with all its systems, its BMS, and tours and film shots to show it with. This page says what is in it, what works, how accurate it is, and what it cannot do. It was written on 2027-01-02, for version 9 of the template.

```
node scripts/office.mjs
```

This runs everything that shows that the office works, and ends with [one table](#results). A job in `nightly.yml` runs it each night on Windows and on macOS.

![The office on a workday in January](images/office/start.jpg)

## What the template contains

| Part | Content |
|---|---|
| **Building** | 17 rooms and 1,524 m²: three floors, a basement, and a fan room on the roof. Open offices, meeting rooms, a reception, a server room, and a restaurant with a kitchen, a cold room and a freezer room |
| **Ventilation** | An air handling unit with a heat wheel, and a damper for the supply air and one for the extract air in each of ten rooms. They follow the people and the CO₂ |
| **Heating** | District heating with a substation, and 33 radiators |
| **Cooling** | A chiller with propane, a cold water tank, 15 rows of chilled beams, a cooler for the server room, and a dry cooler on the roof |
| **Refrigeration** | One plant with propane for the cold room and the freezer room, each with an evaporator that defrosts itself |
| **Electricity** | A main switchboard, three floor boards with breakers, a meter, and a cable to everything that uses power |
| **Water** | Cold water from the street, a hot water station with circulation, and taps in five places |
| **Network** | 105 devices, as the app counts them: everything that has values on the network. The BMS uses 52 of them: 38 over BACnet/IP, 9 over Modbus TCP and 5 over OPC UA. The other 53 are the radiators, the chilled beams and the taps |
| **BMS** | Schedules, setpoints, heating curve, alarms and trends, all set up |
| **Options** | Name, weather, season, insulation, opening hours, and 7 to 55 people |
| **Starting points** | A saved moment in winter and one in summer |
| **Presentation** | A tour of the building, a tour of the BMS, and seven film shots. Six types of equipment have a tour of their own |

[templates/README.md](../templates/README.md#the-office) describes each room and system, and [templates/office/README.md](../templates/office/README.md) how the units were sized and how much energy the building uses in a year.

## What you can do with it

These are the points of section 3 of the spec. Each was tried in the packaged app on Windows 11 on 2027-01-02, by `app/e2e/packaged-office.spec.ts`. The other tests look closer at the same thing.

| Point | Works | Also tested in `app/e2e/` |
|---|---|---|
| **Start:** choose the office, set options, and get a copy that runs | Done | `start-page.spec.ts` |
| **Start:** save a changed building as a template | Done | `start-page.spec.ts` |
| **1.** Move around the building, and cut it open floor by floor | Done | `floors.spec.ts`, `exterior.spec.ts` |
| **2.** Choose a system and see it light up | Done, for air, heat, cooling, electricity and water | `flows.spec.ts`, `heating.spec.ts`, `cooling.spec.ts`, `breaker.spec.ts`, `water.spec.ts` |
| **3.** See inside equipment, how it works, its live values and its history | Done | `details.spec.ts`, `ph-diagram.spec.ts`, `tour.spec.ts` |
| **4.** Switch equipment off and watch what follows | Done | `heating-off.spec.ts`, `breaker.spec.ts` |
| **5.** Change a setting or a size while it runs | Done | `changes.spec.ts` |
| **6.** Add equipment from the library and connect it | Done | `place.spec.ts`, `library.spec.ts`, `ceiling-panel.spec.ts` |
| **7.** Undo, save, and start from a saved moment | Done | `changes.spec.ts`, `files.spec.ts` |
| **8.** Set the outdoor temperature, the people and the time of day | Done. Time only goes forward: to go back, open a saved moment | `weather.spec.ts`, `vav.spec.ts` |
| **9.** Use the BMS: overview, schedules, setpoints, alarms and trends | Done | `bms.spec.ts`, `heating-curve.spec.ts` |
| **10.** Pause, real time, and faster | Done, up to 600× | `time.spec.ts` |
| **11.** Write software for new hardware, add it, and let the BMS control it | Done | `program.spec.ts`, `user-equipment.spec.ts`, `place.spec.ts` |
| **12.** Connect other software over the protocols | Done | `network.spec.ts`, `bacnet.spec.ts`, `opcua.spec.ts` |
| **13.** Save camera paths, hide the panels, and export a 4K video | Done. A shot of 12 seconds in 4K at 60 frames per second took five and a half minutes to export, on a busy computer | `film.spec.ts`, `export.spec.ts` |

| | |
|---|---|
| ![The electricity of the office, from the switchboard to each room](images/office/electricity.jpg) | ![The ventilation of the office](images/office/air.jpg) |
| **Point 2.** Electricity, from the switchboard to each room | **Point 2.** Fresh air to ten rooms |
| ![The chiller, opened, with its cycle beside it](images/office/chiller.jpg) | ![The overview of the BMS](images/office/bms.jpg) |
| **Point 3.** Inside the chiller, with the cycle that runs now | **Point 9.** What the BMS knows |

## Results

Measured on 2027-01-02 on a desktop with Windows 11, an Intel Core i9 with 32 threads and an NVIDIA GeForce RTX 5070 Ti, while other programs used about half of it:

| Part | Measured | Time | Command | Result |
|---|---|---|---|---|
| A week in winter and in summer, with the BMS | 4 runs of 7 days, at most 0.0001% of the heat missing, rooms at most 0 K apart between protocols | 31.2 min | `node tests/templates/run.mjs --only office` | Pass |
| The dependencies between systems | 4 tests passed | 0.5 min | `cargo test --release --package bsim-core --test office_dependencies` | Pass |
| Every device over Modbus, BACnet and OPC UA | 6 tests passed | 0.8 min | `node tests/protocols/run.mjs` | Pass |
| The app, from end to end | 271 tests passed, 1 skipped | 12.7 min | `npx playwright test --reporter list --retries 1 --grep-invert "life.spec.ts\|co2-plant.spec.ts\|store.spec.ts"` | Pass |
| The app with 72 people in the office | 6 tests passed, at least 77 frames per second | 3.1 min | `npx playwright test e2e/life.spec.ts --reporter list --workers 1` | Pass |

- **All of it takes about 45 minutes.** Most of that is four weeks of the building, which run at the same time.
- **The test that is skipped** is only for macOS.
- **The row of the app is from a run of its own,** right after the run of the other four. In that one, a test of the supermarket was too slow.
- **The two files of tests that only look at the supermarket are left out since then.** `npm run e2e` in `app/` runs them with all others.
- **On a busy computer a test can need a second try.** The table then counts it as flaky. The frame rate needs the computer for itself: in a run with much else going on, the app drew with fewer pixels to stay smooth, and the test failed.
- **macOS has not been measured yet.** The job **Office** in `nightly.yml` is to do that. Its first run also has to show whether the computers of GitHub, which have no graphics card, are fast enough for the tests of the app.

## How accurate it is

Each part was compared with a reference. [validation/deviations.md](../validation/deviations.md) has every number, and says what nobody has checked.

| What | Compared with | Largest difference |
|---|---|---|
| A floor for 24 hours without heating | The Modelica Buildings Library | 0.48 °C in a room |
| A floor for two cold days with real weather | The same | 1.9 °C in a room, on a sunny afternoon |
| A whole building for four weeks: heat | A BOPTEST reference building | 6.2% too little |
| The same: room temperature | The same | 0.42 °C on average, and 1.17 °C at most |
| The same: electricity of the fans | The same | 13.0% too much |
| Voltage, current and breakers | Calculations by hand | 1.3% |
| **Chiller, electricity** | **Published data of six propane machines** | **45.8% too much, and 23.7% on average** |
| Chiller, cooling | The same | 8.2% |
| Frost on an evaporator, heat | Measurements of a cooler for cold rooms | 26.0% |

**The office itself has not been compared with a real building.** It has the sizes and the design values of a Swedish office, but it is not a copy of one. In a year it uses much less heat and more electricity than the mean of Swedish offices, for reasons that [its own page](../templates/office/README.md#energy-in-a-year) explains.

<!-- The app shows this part under Help > Known Limits. scripts/changes.mjs knows its heading. -->

## Known limits

What the simulation leaves out or gets wrong. It is the same for every building.

### How far to trust the numbers

- **Refrigeration is the least accurate part.** A chiller uses up to 45.8% more electricity than real machines do, and 23.7% more on average. A coil with frost is up to 26% off in its heat. Defrost, and how fast goods get warm, have not been checked against anything.
- **On sunny days a room can be up to 1.9 °C too cold,** because the sky is as bright everywhere as around the sun. The sun warms no outside walls.
- **No air leaks through walls, windows and outside doors,** and walls lose no heat to a cold sky. A real building needs more heat than this one.
- **The metal of servers and racks stores no heat.** Without cooling, a server room therefore gets warm some minutes too early.
- **The controllers are our own,** and not those of a product. They are not tuned like those of any real unit.
- **No building here has been compared with a real one as a whole.** The parts have, and one whole building has been compared with the calculations of another program.

### What is simplified

- **One temperature in each room.** There is no draught, and it is as warm at the ceiling as at the floor. The streams of air in a room show how much air comes in and how warm it is. Their way through the room is drawn, and not calculated.
- **The pulses in the cables are a symbol.** Their direction and strength are calculated.
- **People, trees, furniture and the city outside are drawn.** How many people are in each room is calculated, but not where they stand.
- **The sun in the picture always stands as over Stockholm,** wherever the building is. The heat of the sun is calculated for the right place.
- **Real weather is there for one place and year:** Stockholm in 2019. Other temperatures can be set by hand.

### What it cannot do

- **Time only goes forward.** To go back, open a saved moment or play a recording.
- **Other programs are not waited for.** Faster than 1×, they see a building that moves too fast. Only the BMS and your own equipment software in step are waited for.
- **While a device does not answer, the building gets slower,** to about 5×, because the BMS waits for it.
- **One building runs at a time.**
- **The top speed depends on the computer.** The app shows the true speed. It gets slower, and never less accurate.

## No code for offices

The template is data only. Nothing in the core, the BMS or the app may depend on it, so that the supermarket and other buildings work in the same way. This was searched on 2027-01-02:

- **The name of a template** decides nothing. `core/tests/template.rs` fails when it is in the code.
- **No id or name from the office** is in the code of the core, the BMS or the app: all 602 ids and names of its rooms, equipment and connections were looked for. What was found are examples in texts and tests, and words that are also used for something else, such as `chiller` and `kitchen`.
- **Furniture** follows the `use` of a room, such as `meeting-room` or `bakery`. It is the same list for every building, and changes only the picture. **A room without a `use` is drawn as an office.** That is a default of the file format, for the small test buildings. Both templates give every room a use.
- **The sun in the picture stands as over Stockholm.** That is a place, and not an office, but it is wrong for a building elsewhere: see [Known limits](#known-limits).

## The film

The app made a film of one minute from a recorded run of the office: the building at dusk, the air handling unit, the heat from the city, the chiller, and the rooms after the heating was shut. Every move in it is a camera path, and everything else comes from the recording. To make one yourself:

1. Start the office in winter, and let time run to a workday at about 16:30.
2. Press **Record**. Do what the film is to show, such as shutting the heating, and let time run for some hours. Stop the recording.
3. Under **Recordings**, play it, and open **Film view**.
4. Press **X**, choose the shots and the size, and export.

The shot **Heat** of the template goes through the ground and through a pipe, and the picture is black for a second. The film has another path there. Under **Edit shots**, you can give it one too.

---

Weather in the pictures and the film: data from SMHI, CC BY 4.0 SE, changed. [assets/CREDITS.md](../assets/CREDITS.md) has the full credit.
